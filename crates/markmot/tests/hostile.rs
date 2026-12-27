//! Pages no person writes: the library returns a text or a refusal on each, and what the checks
//! find, never a panic, and never exhausts the stack.

#![expect(clippy::unwrap_used, reason = "a failed step of a test is a panic")]

use std::fmt::Write as _;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use markmot::{
    Bullet, CHECKS, Checks, Files, Flavor, HeadingGap, LineWidth, Refusal, Repository, Settings,
    check, format,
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
    "\u{200b}", "\u{200d}", "\u{ad}", "Word", "[here](a)", "* [a](#a)\n* [b](#b)\n* [c](#c)\n",
    "```sh a\n", "1) ", "2. ", "[!NOTE]\n", "~~", "\\\n", "<details>\n", "</details>\n",
    "漢字", "\"", "’", "[a]:", "**a**", "<u>", "::: a.b", "İ", "\u{301}",
    "<?a ", "?>", "<![CDATA[", "]]>", "[//]: # (a)\n", "<!-- omit in toc -->\n",
    "<!-- markmot-ignore definition-unused -->\n",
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

/// Return every check, those that need settings with some.
fn every_check() -> Checks {
    let checks = Checks::default()
        .allow_elements(&["br"])
        .and_then(|checks| checks.require_headings(".", &["# a", "## Word"]))
        .and_then(|checks| checks.spell_names(&["Word", "WORDS here", "A"]))
        .and_then(|checks| checks.forbid_words(&["a b", "word", "é"]))
        .and_then(|checks| checks.keep_apart(&["docs", "other"]))
        .unwrap();
    CHECKS
        .iter()
        .fold(checks, |checks, check| checks.enable(check.name).unwrap())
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

/// The pages of one folder, all with the same text, and how many times one is read.
struct Folder {
    /// How many pages it has.
    pages: usize,
    /// Their text.
    text: String,
    /// How many times a page is read.
    reads: usize,
    /// How many times a folder is read.
    listings: usize,
}

impl Files for &mut Folder {
    fn names(&mut self, folder: &str) -> Option<Vec<String>> {
        self.listings += 1;
        let names = (0..self.pages).map(|page| format!("{page}.md"));
        folder.is_empty().then(|| names.collect())
    }

    fn text(&mut self, _path: &str) -> Option<String> {
        self.reads += 1;
        Some(self.text.clone())
    }

    fn flavor(&mut self, _path: &str) -> Option<Flavor> {
        Some(Flavor::default())
    }
}

/// A folder, a page and the settings of git are read once, however many links lead there.
#[test]
fn the_links_between_many_pages_are_checked_quickly() {
    const PAGES: usize = 5_000;
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut folder = Folder {
            pages: PAGES,
            text: "# A\n".to_owned(),
            reads: 0,
            listings: 0,
        };
        let mut repository = Repository::new(&mut folder);
        let mut found = 0;
        for page in 0..PAGES {
            let mut links = String::new();
            for step in 1..=20 {
                let next = (page + step) % PAGES;
                writeln!(links, "[a]({next}.md#a) [b](none-{step}.md)").unwrap();
            }
            let path = format!("{page}.md");
            let findings = repository.check(&path, &links, &Checks::default(), &Flavor::default());
            found += findings.len();
        }
        let _ = sender.send((found, folder.reads, folder.listings));
    });
    let result = receiver.recv_timeout(Duration::from_secs(60));
    assert_eq!(result, Ok((PAGES * 20, PAGES, 2)));
}

/// Return the count of mistakes in `text`, the page `docs/a.md` of a repository of `files` with the
/// folders `folders` in `docs`, and how many folders the run lists.
fn found_among(folders: &[String], files: &[(&str, &str)], text: &str) -> (usize, usize) {
    struct Tree<'a> {
        folders: &'a [String],
        files: &'a [(&'a str, &'a str)],
        listings: usize,
    }
    impl Files for &mut Tree<'_> {
        fn names(&mut self, folder: &str) -> Option<Vec<String>> {
            self.listings += 1;
            match folder {
                "" => {
                    let files = self.files.iter().map(|(name, _)| (*name).to_owned());
                    Some(files.chain(["docs".to_owned()]).collect())
                }
                "docs" => Some(self.folders.to_vec()),
                _ => Some(Vec::new()),
            }
        }
        fn text(&mut self, path: &str) -> Option<String> {
            let file = self.files.iter().find(|(name, _)| *name == path);
            file.map(|(_, text)| (*text).to_owned())
        }
        fn flavor(&mut self, _path: &str) -> Option<Flavor> {
            None
        }
    }
    let flavor = Flavor::from_mkdocs("plugins: [i18n]\n").unwrap();
    let mut tree = Tree {
        folders,
        files,
        listings: 0,
    };
    let found = Repository::new(&mut tree)
        .check("docs/a.md", text, &Checks::default(), &flavor)
        .len();
    (found, tree.listings)
}

#[test]
fn a_site_of_many_folders_lists_few_of_them() {
    let letters = || ('a'..='z').map(String::from);
    let two = || letters().flat_map(|first| letters().map(move |last| first.clone() + &last));
    let links: String = (0..3_000).fold(String::new(), |links, link| {
        links + &format!("[a](none-{link}.md)\n")
    });
    // Other folders are no languages, and too many languages are none.
    let others: Vec<String> = two().map(|name| format!("folder-{name}")).collect();
    let (found, listings) = found_among(&others, &[], &links);
    assert_eq!(found, 3_000);
    assert!(listings < 10, "{listings}");
    let (found, listings) = found_among(&two().collect::<Vec<_>>(), &[], &links);
    assert_eq!(found, 0);
    assert!(listings < 10, "{listings}");
}

/// The time is about 1 s, and was minutes when each folder of a path was read alone.
#[test]
fn long_lists_of_git_end_quickly() {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let list = "**/x*a*b*c?d*\n".repeat((1 << 16) / 14);
        let files = [(".gitignore", list.as_str())];
        let link = |folders: usize, page: usize| {
            let folders = "xa/".repeat(folders);
            format!("[a]({folders}{page}.md)\n")
        };
        let short: String = (0..100).map(|page| link(3, page)).collect();
        let short = found_among(&[], &files, &short).0;
        let long = found_among(&[], &files, &link(333, 1)).0;
        let _ = sender.send((short, long));
    });
    // A path of too many folders cannot be told.
    let result = receiver.recv_timeout(Duration::from_secs(20));
    assert_eq!(result, Ok((100, 0)));
}

#[test]
fn many_languages_end_quickly() {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let languages = ('a'..='j').flat_map(|first| ('a'..='j').map(move |last| (first, last)));
        let languages = languages.map(|(first, last)| format!("{first}{last}"));
        let languages: Vec<String> = languages.collect();
        let mut links = String::new();
        for link in 0..3_000 {
            writeln!(links, "[a](none-{link}.md)").unwrap();
        }
        let _ = sender.send(found_among(&languages, &[], &links).0);
    });
    let result = receiver.recv_timeout(Duration::from_secs(20));
    assert_eq!(result, Ok(3_000));
}

#[test]
fn many_submodules_and_long_paths_end_quickly() {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut modules = String::new();
        for module in 0..100_000 {
            writeln!(modules, "path = libs/{module}").unwrap();
        }
        let mut links = String::new();
        for link in 0..20_000 {
            writeln!(links, "[a](none-{link}.md)").unwrap();
        }
        let files = [(".gitmodules", modules.as_str())];
        let many = found_among(&[], &files, &links).0;
        let long = found_among(&[], &[], &format!("[a]({}a.md)\n", "x/".repeat(80_000))).0;
        let deep = format!("[a]({}a.md)\n", "x/".repeat(2_000)).repeat(1_000);
        let deep = found_among(&[], &[(".gitignore", "*.log\n")], &deep).0;
        let _ = sender.send((many, long, deep));
    });
    let result = receiver.recv_timeout(Duration::from_secs(60));
    assert_eq!(result, Ok((20_000, 0, 0)));
}

#[test]
fn many_tables_of_contents_end_quickly() {
    let list = "* [A](#a)\n* [B](#b)\n* [A](#a)\n\n---\n\n";
    ends_quickly("in a row", list.repeat(20_000));
    let text = format!(
        "{}{}",
        list.repeat(10_000),
        "# A\n\n## B\n\n### C\n\n".repeat(10_000)
    );
    ends_quickly("above many headings", text);
    let text = format!(
        "# {}\n\n{}",
        "a ".repeat(100_000),
        "=== \"T\"\n\n".repeat(20_000)
    );
    ends_quickly("tabs under a long heading", text);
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
            let mut folder = Folder {
                pages: 3,
                text: text.clone(),
                reads: 0,
                listings: 0,
            };
            let mut repository = Repository::new(&mut folder);
            let mut found = check(&text, &checks, flavor);
            found.extend(repository.check("docs/a.md", &text, &checks, flavor));
            for finding in found {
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

/// The time is about 1 s, and more than a minute when each name is looked for at each place.
#[test]
fn many_names_to_spell_are_looked_for_quickly() {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let names: Vec<String> = (0..300).map(|name| format!("The harbour {name}")).collect();
        let checks = Checks::default()
            .spell_names(&names)
            .and_then(|checks| checks.forbid_words(&names))
            .unwrap();
        let text = "the harbours, the tickets.\n\n".repeat(33_000);
        let _ = sender.send(check(&text, &checks, &Flavor::default()).len());
    });
    assert_eq!(receiver.recv_timeout(Duration::from_secs(10)), Ok(0));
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
fn many_lists_under_text_end_quickly() {
    for (block, count) in [
        ("a\n- b\n- c\n\n", 20_000),
        ("a\n- b\n", 40_000),
        ("a\n- b\n  c\n+ d\n", 20_000),
        ("a `b\n- c\n- d\n", 20_000),
        ("* a\n\n    b\n    - c\n    - d\n\n", 10_000),
        ("> a\n> - b\n> - c\n\n", 10_000),
    ] {
        ends_quickly(block, block.repeat(count));
    }
    let under = format!("a\n- b\n{}", "  c\n".repeat(60_000));
    ends_quickly("one item of many lines", under);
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

/// Check that the checks alone read `text` within a few seconds, off a site and on one.
fn is_checked_quickly(name: &str, text: String) {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let site = Flavor::from_mkdocs("plugins: []\n").unwrap();
        let _ = check(&text, &every_check(), &Flavor::default());
        let _ = check(&text, &every_check(), &site);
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
        "\u{200b}",
        "\u{200b}a",
        "*word* ",
        "a      ",
        "<u>",
        "Word a, ",
        "[here](a) ",
        "« word » ",
        "[a](b.md \"word\") ",
        "{word} ",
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
        "# Word Word a\n\nword word word a\n\n",
        "# [a](b)\n\n",
        "# **a**.\n\n",
        "* [a](#a)\n* [b](#b)\n* [c](#c)\n\n---\n\n",
        "[a](#a)\n[b](#b)\n\n## a\n\n## b\n\n## c\n\n",
        "[a]: b\n\na[^a]\n\n[^a]: b\n\n",
        "<!-- [a] -->\n\n    [a]\n\n",
        "**word\nword**\n\n",
        "<!--[a]",
        "a\n- b\n- c\n\n",
        "a\n- b\n",
        "a\n- b\n    - c\n    - d\n\n",
        "1. a\n\nb\n\n2. c\n\n",
        "3. a\n\n<!-- -->\n\n",
        "> [!NOTE]\n> ~~a~~\n\n",
        "- [ ] a\n\nb[^a]\n\n",
        "1) a\n2) b\n\nc\\\nd\n\n",
        "```sh a=b c\nd\n```\n",
        "```sh a=\"b\" c\n",
        "a\n```sh\nb\n```\n- c\n",
        "<div>\n\n- a\n\n</div>\n\n",
        "<div>\n\n- a\n\n",
        "!!! note\n    a\n\n",
    ] {
        is_checked_quickly(block, block.repeat(REPEATS));
    }
}
