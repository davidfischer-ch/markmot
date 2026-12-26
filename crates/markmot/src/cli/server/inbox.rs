//! The messages of the editor, read ahead of those the server answers.
//!
//! A thread reads the input as it comes. The server knows then, before it starts on a request,
//! whether the editor has cancelled it meanwhile.

use std::collections::VecDeque;
use std::io::Read;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use serde_json::Value;

use super::wire::{Failure, Frame, Frames, Message, PARSE_ERROR};

/// The notification that cancels a request.
const CANCEL: &str = "$/cancelRequest";

/// A message, or why it cannot be read.
pub(super) type Received = Result<Message, Failure>;

/// What one read of the input gives.
struct Batch {
    /// The messages, in order.
    messages: Vec<Received>,
    /// Whether nothing of another message was read.
    is_whole: bool,
}

/// The messages that wait.
pub(super) struct Inbox {
    /// What the thread reads, up to the end of the input or to the error that stops it.
    batches: Receiver<Result<Batch, String>>,
    /// The messages read and not taken yet.
    waiting: VecDeque<Received>,
    /// Whether the input was read up to the end of a message.
    is_whole: bool,
    /// Why the input cannot be read any more, if it cannot.
    failure: Option<String>,
}

impl Inbox {
    /// Return the messages of `source`.
    pub(super) fn of(source: impl Read + Send + 'static) -> Self {
        let (sender, batches) = channel();
        thread::spawn(move || read(source, &sender));
        Self {
            batches,
            waiting: VecDeque::new(),
            is_whole: true,
            failure: None,
        }
    }

    /// Return the next message, `None` when none waits.
    pub(super) fn take(&mut self) -> Option<Received> {
        while let Ok(batch) = self.batches.try_recv() {
            self.add(batch);
        }
        self.waiting.pop_front()
    }

    /// Wait for more of the input. Return `false` at its end. After an error, nothing shows where
    /// the next message starts.
    pub(super) fn wait(&mut self) -> Result<bool, String> {
        if let Some(failure) = self.failure.take() {
            return Err(failure);
        }
        let batch = self.batches.recv();
        let more = batch.is_ok();
        if let Ok(batch) = batch {
            self.add(batch);
        }
        Ok(more)
    }

    /// Return whether the input was read up to the end of a message.
    pub(super) fn is_at_an_end(&self) -> bool {
        self.is_whole
    }

    /// Return whether a message that waits cancels the request `id`.
    pub(super) fn cancels(&self, id: &Value) -> bool {
        self.waiting.iter().flatten().any(|message| {
            message.method.as_deref() == Some(CANCEL) && message.params.get("id") == Some(id)
        })
    }

    /// Add `batch` to the messages that wait.
    fn add(&mut self, batch: Result<Batch, String>) {
        match batch {
            Ok(Batch { messages, is_whole }) => {
                self.waiting.extend(messages);
                self.is_whole = is_whole;
            }
            Err(failure) => self.failure = Some(failure),
        }
    }
}

/// Send what each read of `source` gives to `sender`, up to its end or to the first error.
fn read(source: impl Read, sender: &Sender<Result<Batch, String>>) {
    let mut frames = Frames::new(source);
    loop {
        let mut messages = Vec::new();
        let failure = loop {
            match frames.take() {
                Ok(Some(Frame::Body(body))) => messages.push(Message::of(&body)),
                Ok(Some(Frame::TooLong)) => {
                    messages.push(Err(Failure::new(PARSE_ERROR, "the message is too long")));
                }
                Ok(None) => break None,
                Err(failure) => break Some(failure),
            }
        };
        let is_whole = frames.is_at_an_end();
        let mut is_taken = sender.send(Ok(Batch { messages, is_whole })).is_ok();
        let failure = failure.or_else(|| match frames.read() {
            Ok(more) => {
                is_taken &= more;
                None
            }
            Err(error) => Some(format!("standard input: {error}")),
        });
        if let Some(failure) = failure {
            // Nobody is left to tell once the server has stopped.
            let _ = sender.send(Err(failure));
            return;
        }
        if !is_taken {
            return;
        }
    }
}
