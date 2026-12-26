"""`markmot.RefusedError`: a text left as typed, and the line at fault."""

from __future__ import annotations

import pickle
import threading

import pytest

import markmot


@pytest.mark.parametrize(
    ('text', 'line', 'message'),
    [
        # Raw HTML to a blank line, which no try finds: every block of the page is in it.
        ('> a\n<br>\n# B\n' * 400, 2, 'formatting would change its render: CommonMark: `'),
        ('a\n\nb\rc\n', 3, 'a carriage return'),
        (
            'a   b\n\n' + ''.join(f'{"    " * level}!!! note\n' for level in range(40)),
            35,
            'admonitions nested past 32 levels',
        ),
        ('a\n\nb \ud800\n', 3, 'a surrogate alone'),
        ('\udfff', 1, 'a surrogate alone'),
    ],
    ids=['render', 'carriage-return', 'nesting', 'surrogate', 'surrogate-alone'],
)
def test_a_refusal_names_the_line(text: str, line: int, message: str) -> None:
    """The caller then keeps the text as typed."""
    with pytest.raises(markmot.RefusedError, match=message) as caught:
        markmot.format(text)
    assert caught.value.line == line


class Miscounted(str):
    """A text whose own `count` is wrong."""

    def count(self, *_: object) -> int:  # type: ignore[override]
        """Return a number no text gives."""
        return 41


def test_the_line_of_a_surrogate_is_counted_by_str_itself() -> None:
    """A subclass may redefine what it inherits."""
    with pytest.raises(markmot.RefusedError) as caught:
        markmot.format(Miscounted('a\n\ud800\n'))
    assert caught.value.line == 2


def test_a_refusal_with_no_line_known_holds_none() -> None:
    """A caller reads `line` on every refusal, one it makes in its own tests among them."""
    assert issubclass(markmot.RefusedError, ValueError)
    assert markmot.RefusedError('a reason').line is None


def test_a_refusal_keeps_its_line_from_one_process_to_another() -> None:
    """A task queue pickles the error of a task."""
    with pytest.raises(markmot.RefusedError) as caught:
        markmot.format('a\rb\n')
    copy = pickle.loads(pickle.dumps(caught.value))
    assert (type(copy), str(copy), copy.line) == (markmot.RefusedError, str(caught.value), 1)


def test_a_text_that_is_no_string_is_a_type_error() -> None:
    """Bytes hold no text until they are decoded."""
    with pytest.raises(TypeError, match='text takes a str, not bytes'):
        markmot.format(b'a\n')  # type: ignore[arg-type]


@pytest.mark.parametrize('text', ['>' * 20_000 + ' a   b\n', '<div>' * 20_000, '[' * 50_000])
def test_a_text_nested_deep_leaves_the_process_alive(text: str) -> None:
    """A thread's stack holds what the parsers put on it."""
    ended = []

    def attempt() -> None:
        try:
            markmot.format(text)
        except markmot.RefusedError:
            pass
        ended.append(True)

    thread = threading.Thread(target=attempt)
    thread.start()
    thread.join()
    assert ended
