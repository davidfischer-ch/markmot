//! Pages no person writes: the library returns a text or a refusal on each, and what the checks
//! find, never a panic, and never exhausts the stack.

#![expect(clippy::unwrap_used, reason = "a failed step of a test is a panic")]

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use markmot::{
    Bullet, CHECKS, Checks, Flavor, HeadingGap, LineWidth, Refusal, Settings, check, format,
};

/// The pieces a random page is made of: what opens, closes or continues a block or an inline span
/// to one renderer at least.
#[rustfmt::skip]
const PIECES: &[&str] = &[
    "a", "word", "words here", "End.", "Label:", "é", "« ", " »", "\u{a0}", "🎉", "\u{e000}", " ",
    "  ", "    ", "\t", "\n", "\n", "\n", "\n\n", "\n\n", "\r\n", "\n    ", "\n  ", "\n\n    ",
    "* ", "- ", "+ ", "1. ", "2) ", "*", "-", "**", "_", "__", "[ ] ", "# ", "## ", "###", "===",
    "---", "> ", ">", ">>>\n", "`", "``", "```", "~~~", "$", "$$", "|", "| a | b |\n|---|---|\n",
    ":--", "\\", "[", "]", "(", ")", "![", "](x)", "[a]: b", "[^1]", "[^1]: ", "*[A]: ", ": ",
    "<", ">", "<div>", "</div>", "<div markdown>\n", "<pre>", "</pre>", "<!--", "-->", "<br>",
    "!!! note\n", "??? \"T\"\n", "=== \"Tab\"\n", "{{", "}}", "{%", "%}", "{#", "#}", "{% raw %}",
    "{% endraw %}", "{ .a }", "{: #b }", "--8<-- \"f\"", "[TOC]", "[!NOTE]",
    "https://example.org/a", "&amp;", "10", " %", "::: a\n", ":::\n", "/// a\n", "///\n",
    "</textarea>", "<textarea>", "% ", "{{ a }}", "[a][b]", "(a)[b.md]", "[a](#b)", "[^a]:",
    "<!-- markmot-ignore one-title -->\n", "<<<<<<< a\n", ">>>>>>> b\n", "** a **", "\u{fffd}", "\0",
    "\r", "```sh\n", "| a |\n", "<a href=\"b\">", "</a>", "<code>", "</code>", "Ã©", "\u{1a}",
];

/// Return the next number of a sequence from `state`, by xorshift.
fn next(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

/// Return the element of `items` the next number picks.
fn pick<'a, T>(items: &'a [T], state: &mut u64) -> &'a T {
    let count = u64::try_from(items.len()).unwrap();
    &items[usize::try_from(next(state) % count).unwrap()]
}

/// How many times a page checked for its speed holds the same thing.
const REPEATS: usize = 10_000;

/// Return every check.
fn every_check() -> Checks {
    CHECKS.iter().fold(Checks::default(), |checks, check| {
        checks.enable(check.name).unwrap()
    })
}

/// Return settings the next numbers pick.
fn random_settings(state: &mut u64) -> Settings {
    let widths = [
        LineWidth::OFF,
        LineWidth::new(20).unwrap(),
        LineWidth::new(40).unwrap(),
        LineWidth::default(),
    ];
    Settings::default()
        .with_line_width(*pick(&widths, state))
        .with_bullet(*pick(&[Bullet::Star, Bullet::Dash], state))
        .with_blank_lines_before_heading(*pick(&[HeadingGap::One, HeadingGap::Two], state))
}

#[test]
fn a_random_page_is_formatted_or_refused_without_a_panic() {
    let pages =
        std::env::var("MARKMOT_RANDOM_PAGES").map_or(3_000, |count| count.parse::<u64>().unwrap());
    let flavor = Flavor::default();
    let plain = Flavor::from_mkdocs("plugins: []\n").unwrap();
    let checks = every_check();
    for page in 1..=pages {
        let mut state = page.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let count = 1 + next(&mut state) % 60;
        let text: String = (0..count).map(|_| *pick(PIECES, &mut state)).collect();
        let settings = random_settings(&mut state);
        for flavor in [&flavor, &plain] {
            if let Err(Refusal::Panic(message)) = format(&text, &settings, flavor) {
                panic!("page {page}: {message}\n{text:?}");
            }
            let lines = text.split(['\r', '\n']).count();
            for finding in check(&text, &checks, flavor) {
                let place = (finding.line, finding.column);
                let within = (1..=lines).contains(&place.0) && place.1 <= text.chars().count() + 1;
                assert!(within, "page {page}: {place:?}\n{text:?}");
            }
        }
    }
}

/// Check that `text` is formatted or refused, then checked, no panic, on a stack of the size a main
/// thread has.
fn survives(name: &str, text: String) {
    let result = thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(move || {
            let _ = check(&text, &every_check(), &Flavor::default());
            format(&text, &Settings::default(), &Flavor::default())
        })
        .unwrap()
        .join()
        .unwrap();
    assert!(
        !matches!(result, Err(Refusal::Panic(_))),
        "{name}: {result:?}"
    );
}

#[test]
fn a_page_nested_deep_exhausts_no_stack() {
    let deep = 20_000;
    survives("quotes", format!("a\nb\n\n{}c\n", "> ".repeat(deep)));
    survives(
        "emphasis",
        format!(
            "a\nb\n\n{}c{}\n",
            "*a _b ".repeat(deep),
            " d_ e*".repeat(deep)
        ),
    );
    survives(
        "images",
        format!("a\nb\n\n{}c{}\n", "![".repeat(deep), "](x)".repeat(deep)),
    );
    survives("brackets", format!("a\nb\n\n{}c\n", "[".repeat(deep)));
    survives(
        "items on a line",
        format!("a\nb\n\n{}c\n", "* ".repeat(deep)),
    );
    survives("elements", format!("a\nb\n\n{}c\n", "<div>".repeat(deep)));
    survives("braces", format!("a\nb\n\n{}c\n", "{".repeat(deep)));
}

#[test]
fn containers_nested_deep_one_a_line_exhaust_no_stack() {
    let nested = |opening: &str, step: usize| {
        let lines = (0..400).map(|depth| format!("{}{opening}\n", " ".repeat(step * depth)));
        "a\nb\n\n".to_owned() + &lines.collect::<String>()
    };
    survives("items", nested("* a", 4));
    survives("dashes", nested("- a", 2));
    survives("admonitions", nested("!!! note", 4));
    survives("tabs", nested("=== \"A\"", 4));
}

/// Check that `text` is formatted or refused, then checked, within a minute: a work growing as the
/// square of its size would take many.
fn ends_quickly(name: &str, text: String) {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let result = format(&text, &Settings::default(), &Flavor::default());
        let _ = check(&text, &every_check(), &Flavor::default());
        // The test has failed already when nobody receives.
        let _ = sender.send(matches!(result, Err(Refusal::Panic(_))));
    });
    let panicked = receiver.recv_timeout(Duration::from_secs(60));
    assert_eq!(panicked, Ok(false), "{name}");
}

#[test]
fn a_long_list_ends_quickly() {
    ends_quickly("one list", "* a\n".repeat(100_000));
}

#[test]
fn items_holding_blocks_end_quickly() {
    let item = "* a\n\n    ```\n    b\n    ```\n";
    ends_quickly("fences", item.repeat(30_000));
    let block = format!(
        "* a\n\n    ```\n    b\n    ```\n{}",
        "    <br>\n".repeat(50_000)
    );
    ends_quickly("a long block", block);
}

#[test]
fn a_long_list_of_random_items_ends_quickly() {
    let items = [
        "* a\n",
        "- b\n",
        "1. c\n",
        "+ d\n\n",
        "  * e\n",
        "    - f\n",
    ];
    let mut state = 7;
    let text = (0..60_000).map(|_| *pick(&items, &mut state)).collect();
    ends_quickly("items", text);
}

#[test]
fn comments_never_closed_end_quickly() {
    ends_quickly("comments", "<!-- a\n\n".repeat(60_000));
    ends_quickly(
        "comments in items",
        "* <!-- a\n\n  <!-- b\n\n".repeat(20_000),
    );
}

#[test]
fn code_elements_never_closed_end_quickly() {
    ends_quickly("code elements", "a <code>x\n\n".repeat(40_000));
    ends_quickly("end tags", format!("{}a\n", "<code></pre>".repeat(40_000)));
}

#[test]
fn blocks_of_slashes_never_closed_end_quickly() {
    let text = "/// a\n".repeat(160_000) + &"////\n".repeat(160_000);
    ends_quickly("slashes", text);
    let nested = "//// a\n/// b\n".repeat(80_000) + &"/////\n".repeat(160_000);
    ends_quickly("slashes of two counts", nested);
}

#[test]
fn many_tags_on_a_line_end_quickly() {
    ends_quickly("tags", "{{ a }} ".repeat(150_000));
}

#[test]
fn escaped_brackets_and_code_spans_end_quickly() {
    ends_quickly("brackets", format!("a\nb {}\n", "\\[".repeat(200_000)));
    let row = "`a`|".repeat(40_000);
    ends_quickly("code spans in a row", format!("|{row}\n|{row}\n"));
    let row = "\\`` ".repeat(60_000);
    ends_quickly("escaped backticks in a row", format!("|{row}\n|{row}\n"));
}

/// A quote in an item is formatted for two columns at most, the item's own and four spaces: thirty
/// levels of them must not double the work thirty times.
#[test]
fn lists_and_quotes_nested_in_turn_end_quickly() {
    let mut lines = vec!["* a".to_owned(), "* b".to_owned()];
    for _ in 0..30 {
        let quote = lines.iter().map(|line| format!("  > {line}"));
        lines = ["* a".to_owned(), String::new()]
            .into_iter()
            .chain(quote)
            .collect();
    }
    survives("lists and quotes", lines.join("\n") + "\n");
}

/// Check that the checks alone read `text` within a few seconds.
fn is_checked_quickly(name: &str, text: String) {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = check(&text, &every_check(), &Flavor::default());
        // The test has failed already when nobody receives.
        let _ = sender.send(());
    });
    let ended = receiver.recv_timeout(Duration::from_secs(20));
    assert_eq!(ended, Ok(()), "{name}");
}

#[test]
fn a_page_of_one_mistake_many_times_is_checked_quickly() {
    for piece in [
        "![](a) ",
        "[a](#b) ",
        "[a b][c d] ",
        "(a)[https://b] ",
        "[^a] ",
        "**a ** ",
        ":a: ",
        "https://a.b ",
        "<a>https://a.b ",
        "<code>[a](b) ",
        "<code>a</code> ",
        "[](",
        "[a][",
        "(a)[",
        "**",
        "\u{fffd}",
        "Ã©",
    ] {
        is_checked_quickly(piece, piece.repeat(REPEATS));
        is_checked_quickly(piece, format!("{piece}\n\n").repeat(REPEATS));
    }
}

#[test]
fn a_page_of_one_block_many_times_is_checked_quickly() {
    for block in [
        "# a\n\n### a\n\n",
        "#a\n\n",
        "```\na\n\n",
        "```sh\n",
        "1. ```sh\n   a\n   ```\n",
        "--8<--\nhttps://a.b\n",
        "## :a: ![b](c) $d$\n\n[a](#b)\n\n",
        "<div>\n<!-- a\n\n",
        "<!-- a\n\n",
        "<!-- markmot-ignore one-title -->\n\n# a\n\n",
        "<!-- markmot-ignore a -->\n",
        "<pre>\n\n",
        "<pre></div>\n\n",
        "<div>\n**a**\n\n",
        "<div markdown>\n",
        "</div>\n",
        "<h1>\n",
        "<<<<<<< a\n",
        "<<<<<<< a\n>>>>>>> b\n",
        "| a |\n|---|\n| b | c |\n\n| d |\n\n",
        "| a | b |\n|---|\n",
        "[^a]:\n",
        "[^a]:\n\n",
        "[a]: b\n",
        "!!! note\n\n    ![](a)\n\n",
        "=== \"a\"\n\n",
        "{{ a }}\n\n# b\n\n",
        "**a**\n\n",
        "{: #a }\n",
    ] {
        is_checked_quickly(block, block.repeat(REPEATS));
    }
}
