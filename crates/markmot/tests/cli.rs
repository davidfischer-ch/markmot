//! The command, run on real files.

#![expect(clippy::disallowed_methods, reason = "the tests write their own pages")]
#![expect(clippy::unwrap_used, reason = "a failed step of a test is a panic")]

use std::fmt::Write as _;
use std::fs;
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// A page the formatter changes.
const UNFORMATTED: &str = "a   b\n";
/// The same page formatted.
const FORMATTED: &str = "a b\n";

/// Return a page whose render would change in more places than the formatter keeps as written: a
/// quote, a tag alone on the line under it, and a heading.
fn refused() -> String {
    "> a\n<br>\n# B\n".repeat(400)
}

/// Return an empty folder for the test `name`, the root of a repository.
fn folder(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    if path.exists() {
        fs::remove_dir_all(&path).unwrap();
    }
    fs::create_dir_all(path.join(".git")).unwrap();
    path
}

/// Return the path of a new file of `folder` holding `text`, its folders created.
fn file(folder: &Path, name: &str, text: &str) -> PathBuf {
    let path = folder.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, text).unwrap();
    path
}

/// Return the text of the file at `path`.
fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

/// Return the command `markmot` with `arguments`.
fn markmot(arguments: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_markmot"));
    command.args(arguments);
    command
}

/// Return the command `markmot fmt` with `options`.
fn command(options: &[&str]) -> Command {
    let mut command = markmot(&["fmt"]);
    command.args(options);
    command
}

/// Run `markmot check` with `arguments` in `folder`.
fn check(arguments: &[&str], folder: &Path) -> Output {
    let mut command = markmot(&["check"]);
    command
        .args(arguments)
        .current_dir(folder)
        .output()
        .unwrap()
}

/// Run `markmot fmt` with `options` on `path`.
fn fmt(options: &[&str], path: &Path) -> Output {
    command(options).arg(path).output().unwrap()
}

/// Run `markmot fmt` with `options` in `folder`, `text` on its standard input.
fn pipe(options: &[&str], folder: &Path, text: &str) -> Output {
    feed(&mut command(options), folder, text)
}

/// Run `command` in `folder`, `text` on its standard input.
fn feed(command: &mut Command, folder: &Path, text: &str) -> Output {
    let mut child = command
        .current_dir(folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    // A command that ends on its arguments reads nothing, and closes the pipe.
    let _ = input.write_all(text.as_bytes());
    drop(input);
    child.wait_with_output().unwrap()
}

/// Return what `output` holds of the standard output.
fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

/// Return what `output` holds of the standard error.
fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

#[test]
fn a_page_is_formatted_in_place_and_named() {
    let page = file(&folder("in-place"), "page.md", UNFORMATTED);
    let output = fmt(&[], &page);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout(&output), format!("{}\n", page.display()));
    assert_eq!(stderr(&output), "markmot: 1 page changed\n");
    assert_eq!(read(&page), FORMATTED);
    let second = fmt(&[], &page);
    assert_eq!(stdout(&second), "");
    assert_eq!(stderr(&second), "markmot: 0 pages changed\n");
}

#[test]
fn check_and_diff_write_nothing_and_exit_with_1_on_a_change() {
    let root = folder("dry");
    let page = file(&root, "page.md", UNFORMATTED);
    let check = fmt(&["--check"], &page);
    assert_eq!(check.status.code(), Some(1));
    assert_eq!(stdout(&check), format!("{}\n", page.display()));
    let diff = fmt(&["--diff"], &page);
    assert_eq!(diff.status.code(), Some(1));
    assert!(
        stdout(&diff).contains("-a   b\n+a b\n"),
        "{}",
        stdout(&diff)
    );
    assert_eq!(read(&page), UNFORMATTED);
    let formatted = file(&root, "formatted.md", FORMATTED);
    for option in ["--check", "--diff"] {
        let output = fmt(&[option], &formatted);
        assert_eq!(output.status.code(), Some(0));
        assert_eq!(stdout(&output), "");
    }
}

#[test]
fn the_standard_input_is_formatted_to_the_standard_output() {
    let root = folder("pipe");
    file(&root, "markmot.toml", "bullet = \"-\"\n");
    let output = pipe(&["-"], &root, "* a   b\n");
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout(&output), "- a b\n");
    assert_eq!(stderr(&output), "");
    let check = pipe(&["--check", "-"], &root, "* a   b\n");
    assert_eq!(
        (check.status.code(), stdout(&check)),
        (Some(1), String::new())
    );
    let formatted = pipe(&["--check", "-"], &root, "- a b\n");
    assert_eq!(formatted.status.code(), Some(0));
    let diff = pipe(&["--diff", "-"], &root, "* a\n");
    assert_eq!(diff.status.code(), Some(1));
    assert!(stdout(&diff).contains("-* a\n+- a\n"), "{}", stdout(&diff));
}

#[test]
fn a_refused_standard_input_leaves_the_standard_output_empty() {
    let output = pipe(&["-"], &folder("pipe-refused"), &refused());
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout(&output), "");
    let message = stderr(&output);
    assert!(
        message.starts_with("markmot: <stdin>:2: formatting would change its render: CommonMark: "),
        "{message}"
    );
}

#[test]
fn the_standard_input_takes_no_other_path() {
    let output = pipe(&["-", "page.md"], &folder("pipe-and-page"), "a\n");
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout(&output), "");
}

#[test]
fn a_page_whose_render_would_change_is_left_as_written() {
    let page = file(&folder("refused"), "page.md", &refused());
    let output = fmt(&[], &page);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout(&output), "");
    let expected = format!(
        "markmot: {}:2: formatting would change its render: CommonMark: ",
        page.display()
    );
    assert!(
        stderr(&output).starts_with(&expected),
        "{}",
        stderr(&output)
    );
    assert_eq!(read(&page), refused());
    assert_eq!(fmt(&["--check"], &page).status.code(), Some(1));
}

#[test]
fn a_block_that_would_render_otherwise_is_left_as_written_alone() {
    let kept = " * b\n  ***\n";
    let written = format!("a   b\n\n{kept}\nc\n\nd   e\n");
    let formatted = format!("a   b\n\n{kept}\nc\n\nd e\n");
    let page = file(&folder("held"), "page.md", &written);
    let warning = |line: usize, blocks: &str, them: &str| {
        format!(
            "{}:{line}: {blocks} left as written: formatting {them} would change the render\n",
            page.display()
        )
    };
    let one = warning(3, "1 block", "it");
    let output = fmt(&["--check"], &page);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        stderr(&output),
        format!("markmot: {one}markmot: 1 page would change\n")
    );
    let output = fmt(&[], &page);
    assert_eq!(
        stderr(&output),
        format!("markmot: {one}markmot: 1 page changed\n")
    );
    assert_eq!(read(&page), formatted);
    // The page is formatted: nothing is left to change, and the block is named still.
    let output = fmt(&["--check"], &page);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stderr(&output),
        format!("markmot: {one}markmot: 0 pages would change\n")
    );

    let twice = format!("{formatted}\n{kept}");
    file(page.parent().unwrap(), "page.md", &twice);
    let two = warning(3, "2 blocks", "them");
    assert!(stderr(&fmt(&["--check"], &page)).starts_with(&format!("markmot: {two}")));
}

/// Two bullets make two lists to CommonMark, which one bullet would join.
#[test]
fn two_lists_told_apart_by_their_bullets_keep_them() {
    let page = file(&folder("two-lists"), "page.md", "# A\n\n* a   b\n- c\n");
    let output = fmt(&["--check"], &page);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(fmt(&[], &page).status.code(), Some(0));
    assert_eq!(read(&page), "# A\n\n* a b\n- c\n");
}

/// CommonMark reads a sub-list two spaces under `1. ` out of its item: the list keeps its place,
/// and the rest of the page is formatted.
#[test]
fn a_list_that_cannot_nest_is_left_as_written_alone() {
    let kept = "1. Frabble the drum.\n  * once\n2. Tolk the gate.\n";
    let text = format!("# Title\n\n* plorb\n\n* zint\n\n{kept}");
    let page = file(&folder("kept-list"), "page.md", &text);
    let output = fmt(&[], &page);
    assert_eq!(stderr(&output), "markmot: 1 page changed\n");
    assert_eq!(read(&page), format!("# Title\n\n* plorb\n* zint\n\n{kept}"));
}

#[test]
fn a_page_whose_jinja_never_closes_is_left_as_written_its_line_named() {
    let text = "Prose   filled\nagain.\n\n{{ never_closed(\n";
    let root = folder("jinja");
    let page = file(&root, "page.md", text);
    file(&root, "mkdocs.yml", "plugins: [macros]\n");
    let output = fmt(&[], &page);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(read(&page), text);
    let expected = "page.md:4: its Jinja cannot be read: a tag never closed; left as written\n";
    assert!(stderr(&output).contains(expected), "{}", stderr(&output));
    fs::remove_file(root.join("mkdocs.yml")).unwrap();
    assert_eq!(fmt(&[], &page).status.code(), Some(0));
    assert_eq!(read(&page), "Prose filled again.\n\n{{ never_closed(\n");
}

#[test]
fn the_flavor_is_the_nearest_mkdocs_yml_s() {
    let root = folder("flavor");
    let config = "plugins:\n  - macros:\n      j2_variable_start_string: '[['\n      \
                  j2_variable_end_string: ']]'\n";
    file(&root, "mkdocs.yml", config);
    let tag = format!("[[ m('{}') ]]", "a ".repeat(60).trim_end());
    let page = file(&root, "docs/page.md", &format!("Text\n{tag} after.\n"));
    assert_eq!(fmt(&[], &page).status.code(), Some(0));
    assert_eq!(read(&page), format!("Text\n{tag}\nafter.\n"));
}

/// Return a `mkdocs.yml` whose aliases expand to a million nodes.
fn alias_bomb() -> String {
    let mut config = "a0: &a0 [x, x, x, x, x, x, x, x, x, x]\n".to_owned();
    for level in 1..6 {
        let row = vec![format!("*a{}", level - 1); 10].join(", ");
        writeln!(config, "a{level}: &a{level} [{row}]").unwrap();
    }
    config + "plugins: [search]\nmarkdown_extensions: *a5\n"
}

#[test]
fn a_wrong_mkdocs_yml_leaves_its_pages_and_the_others_are_formatted() {
    let cases = [
        (alias_bomb(), "mkdocs.yml:5: YAML over 100000 nodes"),
        ("plugins: [macros\nsite: a\n".to_owned(), "mkdocs.yml:"),
        ("plugins: macros\n".to_owned(), "mkdocs.yml: plugins takes"),
        (
            "plugins:\n  - macros: on\n".to_owned(),
            "mkdocs.yml: macros takes",
        ),
        (
            "markdown_extensions: 3\n".to_owned(),
            "mkdocs.yml: markdown_extensions takes",
        ),
        ("- plugins\n".to_owned(), "mkdocs.yml: "),
        (
            "plugins: [!ENV PLUGIN]\n".to_owned(),
            "mkdocs.yml: plugins: the environment variable PLUGIN has no default",
        ),
    ];
    for (index, (config, expected)) in cases.into_iter().enumerate() {
        let root = folder(&format!("wrong-site-{index}"));
        file(&root, "site/mkdocs.yml", &config);
        let left = [
            file(&root, "site/a.md", UNFORMATTED),
            file(&root, "site/docs/b.md", UNFORMATTED),
        ];
        let other = file(&root, "z.md", UNFORMATTED);
        let output = fmt(&[], &root);
        assert_eq!(output.status.code(), Some(2), "{config}");
        let message = stderr(&output);
        assert_eq!(message.matches(expected).count(), 1, "{message}");
        assert!(message.contains("1 page changed, 2 pages left as written"));
        for page in &left {
            assert_eq!(read(page), UNFORMATTED);
        }
        assert_eq!(read(&other), FORMATTED);
        let piped = pipe(&["-"], &root.join("site"), UNFORMATTED);
        assert_eq!(
            (piped.status.code(), stdout(&piped)),
            (Some(2), String::new())
        );
    }
}

/// A page whose macro sits past the width: the formatter moves the tag when it reads Jinja, and
/// breaks inside it when it reads none.
fn page_with_a_macro(folder: &Path, name: &str) -> PathBuf {
    let tag = format!("{{{{ m('{}') }}}}", "a ".repeat(60).trim_end());
    file(folder, name, &format!("Text\n{tag} after.\n"))
}

/// Return whether the page at `path`, of `page_with_a_macro`, was formatted with its macro read.
fn macro_is_read(path: &Path) -> bool {
    read(path).lines().count() == 3
}

#[test]
fn a_key_given_twice_in_a_mkdocs_yml_takes_its_last_value() {
    let root = folder("duplicate-key");
    file(&root, "mkdocs.yml", "plugins: []\nplugins: [macros]\n");
    let page = page_with_a_macro(&root, "page.md");
    let output = fmt(&[], &page);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stderr(&output), "markmot: 1 page changed\n");
    assert!(macro_is_read(&page), "{}", read(&page));
}

#[test]
fn a_site_is_read_from_mkdocs_yaml_after_mkdocs_yml() {
    let root = folder("mkdocs-yaml");
    file(&root, "mkdocs.yaml", "plugins: [macros]\n");
    file(&root, "both/mkdocs.yaml", "plugins: [macros]\n");
    file(&root, "both/mkdocs.yml", "plugins: []\n");
    file(&root, "none/mkdocs.yaml", "plugins: []\n");
    let read_in = page_with_a_macro(&root, "page.md");
    let others = [
        page_with_a_macro(&root, "both/page.md"),
        page_with_a_macro(&root, "none/page.md"),
    ];
    assert_eq!(fmt(&[], &root).status.code(), Some(0));
    assert!(macro_is_read(&read_in));
    for page in &others {
        assert!(!macro_is_read(page), "{}", read(page));
    }
}

#[test]
fn a_mkdocs_yml_takes_what_the_file_it_inherits_from_sets() {
    let root = folder("inherit");
    file(&root, "base/root.yml", "plugins: [macros]\n");
    file(&root, "base/mkdocs.yml", "INHERIT: root.yml\nplugins: []\n");
    file(&root, "a/mkdocs.yml", "INHERIT: ../base/root.yml\n");
    file(&root, "b/mkdocs.yml", "INHERIT: ../base/mkdocs.yml\n");
    let read_in = page_with_a_macro(&root, "a/page.md");
    let plain = page_with_a_macro(&root, "b/page.md");
    let output = fmt(&[], &root);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(macro_is_read(&read_in), "{}", read(&read_in));
    assert!(!macro_is_read(&plain), "{}", read(&plain));
}

#[test]
fn a_mkdocs_yml_that_cannot_inherit_is_an_error() {
    let outside = folder("inherit-outside");
    let secret = file(&outside, "secret.yml", "token: hunter2\n");
    let root = folder("inherit-wrong");
    file(&root, "cycle/mkdocs.yml", "INHERIT: other.yml\n");
    file(&root, "cycle/other.yml", "INHERIT: mkdocs.yml\n");
    file(&root, "missing/mkdocs.yml", "INHERIT: other.yml\n");
    file(&root, "list/mkdocs.yml", "INHERIT: [other.yml]\n");
    let outer = format!("INHERIT: {}\n", secret.display());
    file(&root, "outside/mkdocs.yml", &outer);
    for level in 0..12 {
        let text = format!("INHERIT: {}.yml\n", level + 1);
        file(&root, &format!("deep/{level}.yml"), &text);
    }
    file(&root, "deep/mkdocs.yml", "INHERIT: 0.yml\n");
    for (name, expected) in [
        ("cycle", "a cycle"),
        ("missing", "INHERIT"),
        ("list", "INHERIT takes"),
        ("outside", "outside the repository"),
        ("deep", "over 10 levels"),
    ] {
        let page = file(&root, &format!("{name}/page.md"), UNFORMATTED);
        let output = fmt(&[], &page);
        assert_eq!(output.status.code(), Some(2), "{name}");
        let message = stderr(&output);
        assert!(message.contains(expected), "{message}");
        assert!(!message.contains("hunter2"), "{message}");
        assert_eq!(read(&page), UNFORMATTED);
    }
}

#[test]
fn every_page_of_a_site_that_forces_its_macros_has_its_jinja_read() {
    let root = folder("force-render");
    let config = "plugins:\n  - macros:\n      render_by_default: false\n";
    file(&root, "plain/mkdocs.yml", config);
    let forced = format!("{config}      force_render_paths: |\n        docs/\n");
    file(&root, "forced/mkdocs.yml", &forced);
    let plain = page_with_a_macro(&root, "plain/page.md");
    let page = page_with_a_macro(&root, "forced/page.md");
    assert_eq!(fmt(&[], &root).status.code(), Some(0));
    assert!(!macro_is_read(&plain), "{}", read(&plain));
    assert!(macro_is_read(&page), "{}", read(&page));
}

/// MkDocs joins the path to the folder of the link, the one of the file it is given.
#[cfg(unix)]
#[test]
fn a_linked_mkdocs_yml_inherits_from_the_folder_of_the_link() {
    use std::os::unix::fs::symlink;

    let root = folder("inherit-link");
    file(&root, "shared/mkdocs.yml", "INHERIT: base.yml\n");
    file(&root, "shared/base.yml", "plugins: []\n");
    file(&root, "site/base.yml", "plugins: [macros]\n");
    symlink("../shared/mkdocs.yml", root.join("site/mkdocs.yml")).unwrap();
    let page = page_with_a_macro(&root, "site/page.md");
    let output = fmt(&[], &page);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(macro_is_read(&page), "{}", read(&page));
}

/// A tag past the limit would be broken as text.
#[test]
fn a_page_holding_too_many_tags_that_are_no_jinja_is_left_as_written() {
    let text = format!("{}\n\na   b {{{{ c(\n  1) }}}}\n", "{{ ".repeat(101));
    let page = file(&folder("many-tags"), "page.md", &text);
    let output = fmt(&[], &page);
    assert_eq!(output.status.code(), Some(0));
    assert!(
        stderr(&output).contains("over 100 tags"),
        "{}",
        stderr(&output)
    );
    assert_eq!(read(&page), text);
}

/// Settings linked outside the repository, to a file that is gone or to a folder: none is read, and
/// no message holds a line of one.
#[cfg(unix)]
#[test]
fn a_settings_file_that_is_not_one_of_the_repository_is_an_error() {
    use std::os::unix::fs::symlink;

    // A file outside the repository: on Linux, the one holding the variables of the process.
    let environment = if cfg!(target_os = "linux") {
        "/proc/self/environ"
    } else {
        "/etc/hosts"
    };
    let outside = folder("settings-outside");
    file(&outside, "secret", "TOKEN=hunter2\n");
    for name in [
        "markmot.toml",
        "pyproject.toml",
        "mkdocs.yml",
        "mkdocs.yaml",
    ] {
        for (case, target, expected) in [
            ("outside", "../settings-outside/secret", "outside the repo"),
            ("environment", environment, "outside the repo"),
            ("dangling", "gone", "does not exist"),
            ("folder", ".git", "not a regular file"),
        ] {
            let root = folder(&format!("settings-{case}-{name}"));
            symlink(target, root.join(name)).unwrap();
            let page = file(&root, "page.md", UNFORMATTED);
            let output = fmt(&[], &page);
            assert_eq!(output.status.code(), Some(2), "{case} {name}");
            let message = stderr(&output);
            assert!(message.contains(name), "{message}");
            assert!(message.contains(expected), "{message}");
            assert!(!message.contains("hunter2"), "{message}");
            assert_eq!(read(&page), UNFORMATTED);
        }
    }
}

/// A file of secrets of the repository itself, linked as its settings.
#[cfg(unix)]
#[test]
fn no_message_quotes_a_line_of_a_settings_file() {
    use std::os::unix::fs::symlink;

    for (index, secret) in ["TOKEN=hunter2\n", "a: hunter2: b\n", "\"hunter2\n"]
        .into_iter()
        .enumerate()
    {
        for name in ["markmot.toml", "pyproject.toml", "mkdocs.yml"] {
            let root = folder(&format!("settings-secret-{index}-{name}"));
            file(&root, ".env", secret);
            symlink(".env", root.join(name)).unwrap();
            let page = file(&root, "page.md", UNFORMATTED);
            let output = fmt(&[], &page);
            assert_eq!(output.status.code(), Some(2), "{name}: {secret}");
            let message = stderr(&output);
            assert!(message.contains(&format!("{name}:1: ")) || name == "mkdocs.yml");
            assert!(!message.contains("hunter2"), "{message}");
        }
    }
}

#[test]
fn a_wrong_settings_file_is_reported_once_and_the_other_pages_go_on() {
    let root = folder("settings-once");
    file(&root, "inner/markmot.toml", "\nbullet = \"+\"\n");
    let left = [
        file(&root, "inner/a.md", UNFORMATTED),
        file(&root, "inner/deep/b.md", UNFORMATTED),
    ];
    let page = file(&root, "z.md", UNFORMATTED);
    let output = fmt(&[], &root);
    assert_eq!(output.status.code(), Some(2));
    let message = stderr(&output);
    let settings = root.join("inner").join("markmot.toml");
    let expected = format!(
        "markmot: {}:2: bullet takes * or -, not +\n",
        settings.display()
    );
    assert_eq!(message.matches(&expected).count(), 1, "{message}");
    assert_eq!(message.lines().count(), 2, "{message}");
    for page in &left {
        assert_eq!(read(page), UNFORMATTED);
    }
    assert_eq!(read(&page), FORMATTED);
}

/// Outside a repository, the settings of a folder above the one the command runs in, or above the
/// one named, are another project's.
#[test]
fn the_search_for_settings_without_a_repository_ends_at_the_current_or_the_named_folder() {
    let root = std::env::temp_dir().join(format!("markmot-search-{}", std::process::id()));
    file(&root, "markmot.toml", "bullet = \"-\"\n");
    let paths = ["here/docs/page.md", "named/docs/page.md", "file/page.md"];
    let pages = paths.map(|name| file(&root, name, "- a\n"));
    let run = |folder: &Path, path: &str| {
        let output = command(&[]).current_dir(folder).arg(path).output();
        output.unwrap().status.code()
    };
    assert_eq!(run(&root.join("here"), "docs/page.md"), Some(0));
    let named = root.join("named");
    assert_eq!(run(&root.join("here"), named.to_str().unwrap()), Some(0));
    let page = pages[2].to_str().unwrap();
    assert_eq!(run(&root.join("here"), page), Some(0));
    let texts = pages.map(|page| read(&page));
    let inner = file(&root, "inner/page.md", "* a\n");
    let above = run(&root, "inner/page.md");
    let found = read(&inner);
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(texts, ["* a\n", "* a\n", "* a\n"]);
    assert_eq!((above, found.as_str()), (Some(0), "- a\n"));
}

/// Outside a repository, the folder named is the last one searched.
#[cfg(unix)]
#[test]
fn a_settings_file_linked_out_of_the_folder_named_names_that_folder() {
    use std::os::unix::fs::symlink;

    let root = std::env::temp_dir().join(format!("markmot-linked-{}", std::process::id()));
    file(&root, "shared.toml", "bullet = \"-\"\n");
    let page = file(&root, "named/page.md", UNFORMATTED);
    symlink("../shared.toml", root.join("named/markmot.toml")).unwrap();
    let named = fs::canonicalize(page.parent().unwrap()).unwrap();
    let output = fmt(&[], &named);
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(output.status.code(), Some(2));
    let expected = format!(
        "a link to a file outside {}, the last folder searched\n",
        named.display()
    );
    assert!(stderr(&output).contains(&expected), "{}", stderr(&output));
}

/// Some editors open a file on that mark, which is no part of its first key.
#[test]
fn a_byte_order_mark_opening_a_settings_file_is_left_out() {
    for (name, text) in [
        ("markmot.toml", "\u{feff}bullet = \"-\"\n"),
        ("pyproject.toml", "\u{feff}[tool.markmot]\nbullet = \"-\"\n"),
    ] {
        let root = folder(&format!("mark-{name}"));
        file(&root, name, text);
        let page = file(&root, "page.md", "* a\n");
        assert_eq!(fmt(&[], &page).status.code(), Some(0), "{name}");
        assert_eq!(read(&page), "- a\n", "{name}");
    }
    let root = folder("mark-mkdocs");
    file(&root, "mkdocs.yml", "\u{feff}plugins: [macros]\n");
    let page = page_with_a_macro(&root, "page.md");
    assert_eq!(fmt(&[], &page).status.code(), Some(0));
    assert!(macro_is_read(&page), "{}", read(&page));
}

/// How a site reads its pages is no choice of the project the page is in: MkDocs reads that file
/// wherever it is, and the ones it inherits from.
#[test]
fn a_mkdocs_yml_above_the_page_counts_without_a_repository() {
    let root = std::env::temp_dir().join(format!("markmot-site-{}", std::process::id()));
    file(&root, "base.yml", "plugins: [macros]\n");
    file(&root, "above/mkdocs.yml", "INHERIT: ../base.yml\n");
    file(&root, "secret/mkdocs.yml", "INHERIT: ../.env\n");
    file(&root, ".env", "TOKEN=hunter2: b: c\n");
    let page = page_with_a_macro(&root, "above/site/docs/page.md");
    let output = fmt(&[], page.parent().unwrap());
    let secret = page_with_a_macro(&root, "secret/page.md");
    let wrong = fmt(&[], &secret);
    let read_in = macro_is_read(&page);
    let text = read(&page);
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(read_in, "{text}");
    assert_eq!(wrong.status.code(), Some(2));
    assert!(!stderr(&wrong).contains("hunter2"), "{}", stderr(&wrong));
}

#[test]
fn the_settings_are_the_nearest_file_s_and_an_option_takes_precedence() {
    let root = folder("settings");
    let text = "- a\n\n# B\n\nc\nd\n";
    file(&root, "pyproject.toml", "[tool.markmot]\nbullet = \"-\"\n");
    let outer = file(&root, "outer.md", text);
    // A project with no table of its own is passed over.
    file(&root, "plain/pyproject.toml", "[project]\nname = \"a\"\n");
    let plain = file(&root, "plain/page.md", text);
    file(
        &root,
        "both/pyproject.toml",
        "[tool.markmot]\nbullet = \"-\"\n",
    );
    let own = "line-width = false\nblank-lines-before-heading = 1\n";
    file(&root, "both/markmot.toml", own);
    let both = file(&root, "both/page.md", text);
    let overridden = file(&root, "both/overridden.md", text);
    for page in [&outer, &plain, &both] {
        assert_eq!(fmt(&[], page).status.code(), Some(0));
    }
    let options = [
        "--bullet",
        "-",
        "--line-width",
        "80",
        "--blank-lines-before-heading",
        "2",
    ];
    assert_eq!(fmt(&options, &overridden).status.code(), Some(0));
    assert_eq!(read(&outer), "- a\n\n\n# B\n\nc d\n");
    assert_eq!(read(&plain), "- a\n\n\n# B\n\nc d\n");
    assert_eq!(read(&both), "* a\n\n# B\n\nc\nd\n");
    assert_eq!(read(&overridden), "- a\n\n\n# B\n\nc d\n");
}

#[test]
fn the_search_for_settings_ends_at_the_root_of_the_repository() {
    let root = folder("repository-root");
    file(&root, "markmot.toml", "bullet = \"-\"\n");
    let page = file(&root, "inner/page.md", "- a\n");
    fs::create_dir(root.join("inner/.git")).unwrap();
    assert_eq!(fmt(&[], &page).status.code(), Some(0));
    assert_eq!(read(&page), "* a\n");
}

#[test]
fn a_wrong_setting_leaves_the_page_and_names_the_file() {
    let cases = [
        (
            "markmot.toml",
            "bullets = \"-\"\n",
            "unknown field `bullets`",
        ),
        (
            "markmot.toml",
            "line-width = 10\n",
            "line-width takes a number from 20 up, or false, not 10",
        ),
        ("markmot.toml", "line-width = true\n", "or false, not true"),
        (
            "markmot.toml",
            "line-width = \"100\"\n",
            "or false, not \"100\"",
        ),
        (
            "markmot.toml",
            "bullet = \"+\"\n",
            "bullet takes * or -, not +",
        ),
        (
            "markmot.toml",
            "blank-lines-before-heading = 3\n",
            "takes 1 or 2, not 3",
        ),
        ("markmot.toml", "\nbullet = \n", "markmot.toml:2: "),
        (
            "pyproject.toml",
            "[tool.markmot]\nwidth = 80\n",
            "pyproject.toml:2: unknown field `width`",
        ),
        (
            "pyproject.toml",
            "[tool.markmot]\n\nbullet = 3\n",
            "pyproject.toml:3: bullet takes * or -, not 3",
        ),
    ];
    for (index, (name, settings, expected)) in cases.into_iter().enumerate() {
        let root = folder(&format!("wrong-setting-{index}"));
        file(&root, name, settings);
        let page = file(&root, "page.md", UNFORMATTED);
        let output = fmt(&[], &page);
        assert_eq!(output.status.code(), Some(2), "{settings}");
        let message = stderr(&output);
        assert!(
            message.contains(name) && message.contains(expected),
            "{message}"
        );
        assert_eq!(read(&page), UNFORMATTED);
    }
    let page = file(&folder("wrong-option"), "page.md", UNFORMATTED);
    let output = fmt(&["--line-width", "10"], &page);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(read(&page), UNFORMATTED);
}

#[test]
fn a_folder_gives_its_pages_but_those_of_tools() {
    let root = folder("walk");
    let taken = ["page.md", "docs/deep/page.markdown", ".hidden/page.md"];
    let left = [
        "page.txt",
        "node_modules/a/page.md",
        "target/page.md",
        ".git/page.md",
        ".github/page.md",
        "docs/.gitlab/deep/page.md",
    ];
    for name in taken.iter().chain(&left) {
        file(&root, name, UNFORMATTED);
    }
    assert_eq!(fmt(&[], &root).status.code(), Some(0));
    for name in taken {
        assert_eq!(read(&root.join(name)), FORMATTED, "{name}");
    }
    for name in left {
        assert_eq!(read(&root.join(name)), UNFORMATTED, "{name}");
    }
    assert_eq!(fmt(&[], &root.join(".github")).status.code(), Some(0));
    assert_eq!(read(&root.join(".github/page.md")), FORMATTED);
}

/// A hook such as pre-commit's names the pages one by one.
#[test]
fn a_page_of_a_folder_not_entered_is_formatted_when_it_is_named() {
    let root = folder("named-one-by-one");
    let page = file(&root, ".github/pull_request_template.md", UNFORMATTED);
    assert_eq!(fmt(&[], &root).status.code(), Some(0));
    assert_eq!(read(&page), UNFORMATTED);
    assert_eq!(fmt(&[], &page).status.code(), Some(0));
    assert_eq!(read(&page), FORMATTED);
}

#[test]
fn a_path_that_is_missing_is_reported_and_the_others_are_formatted() {
    let root = folder("missing");
    let page = file(&root, "page.md", UNFORMATTED);
    let output = command(&[])
        .arg(root.join("gone"))
        .arg(&page)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("gone: "), "{}", stderr(&output));
    assert_eq!(read(&page), FORMATTED);
}

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_read_is_reported_and_the_others_are_formatted() {
    use std::os::unix::fs::PermissionsExt;

    let root = folder("closed-folder");
    let page = file(&root, "page.md", UNFORMATTED);
    let closed = file(&root, "closed/page.md", UNFORMATTED);
    let folder = closed.parent().unwrap();
    fs::set_permissions(folder, fs::Permissions::from_mode(0o000)).unwrap();
    // The administrator reads any folder: there is nothing to report.
    let readable = fs::read_dir(folder).is_ok();
    let output = fmt(&[], &root);
    fs::set_permissions(folder, fs::Permissions::from_mode(0o755)).unwrap();
    if readable {
        return;
    }
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("closed: "), "{}", stderr(&output));
    assert_eq!(read(&page), FORMATTED);
}

#[cfg(unix)]
#[test]
fn a_control_character_is_printed_escaped() {
    let root = folder("control");
    let page = file(&root, "a\u{1b}[31m\nb.md", UNFORMATTED);
    file(&root, "refused\u{7}.md", &refused());
    let missing = fmt(&[], &root.join("gone\u{1b}"));
    let diff = fmt(&["--diff"], &page);
    let output = fmt(&[], &root);
    let listed = stdout(&output);
    assert!(listed.ends_with("a\\u{1b}[31m\\nb.md\n"), "{listed}");
    assert_eq!(listed.lines().count(), 1);
    for text in [&stderr(&output), &stderr(&missing), &stdout(&diff)] {
        assert!(!text.contains(['\u{1b}', '\u{7}']), "{text:?}");
    }
    file(&root, "markmot.toml", "bullet = \"\\u001b[31m\"\n");
    let message = stderr(&fmt(&[], &page));
    assert!(message.contains("not \\u{1b}[31m"), "{message:?}");
}

/// A pipe nobody writes to would block whoever opens it and waits.
#[cfg(unix)]
#[test]
fn a_pipe_is_no_page_and_blocks_no_run() {
    let root = folder("fifo");
    let made = Command::new("mkfifo").arg(root.join("page.md")).status();
    if !made.is_ok_and(|status| status.success()) {
        return;
    }
    let output = fmt(&[], &root.join("page.md"));
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("page.md: not a regular file"));
}

#[cfg(unix)]
#[test]
fn a_page_with_several_hard_links_is_left_as_it_is() {
    let root = folder("hard-links");
    let page = file(&root, "page.md", UNFORMATTED);
    fs::hard_link(&page, root.join("other")).unwrap();
    let output = fmt(&[], &page);
    assert_eq!(output.status.code(), Some(2));
    assert!(
        stderr(&output).contains("hard links"),
        "{}",
        stderr(&output)
    );
    assert_eq!(read(&page), UNFORMATTED);
    assert_eq!(fmt(&["--check"], &page).status.code(), Some(1));
}

#[cfg(unix)]
#[test]
fn a_walk_follows_no_link_and_a_linked_page_named_is_formatted() {
    use std::os::unix::fs::symlink;

    let outside = folder("links-outside");
    let page = file(&outside, "page.md", UNFORMATTED);
    let root = folder("links");
    symlink(&outside, root.join("folder")).unwrap();
    symlink(&page, root.join("link.md")).unwrap();
    assert_eq!(stderr(&fmt(&[], &root)), "markmot: 0 pages changed\n");
    assert_eq!(read(&page), UNFORMATTED);
    assert_eq!(fmt(&[], &root.join("link.md")).status.code(), Some(0));
    assert_eq!(read(&page), FORMATTED);
    assert!(root.join("link.md").is_symlink());
}

#[test]
fn a_page_that_cannot_be_read_is_reported_and_the_others_are_formatted() {
    let root = folder("unreadable");
    fs::write(root.join("a.md"), [b'a', 0xff]).unwrap();
    let page = file(&root, "b.md", UNFORMATTED);
    let output = fmt(&[], &root);
    assert_eq!(output.status.code(), Some(2));
    assert!(
        stderr(&output).contains("a.md: not UTF-8 text"),
        "{}",
        stderr(&output)
    );
    assert!(stderr(&output).contains("1 page changed, 1 page left as written"));
    assert_eq!(read(&page), FORMATTED);
    let missing = fmt(&[], &root.join("missing.md"));
    assert_eq!(missing.status.code(), Some(2));
    assert!(
        stderr(&missing).contains("missing.md: "),
        "{}",
        stderr(&missing)
    );
}

/// A page with one mistake.
const UNDESCRIBED: &str = "# A\n\n![](a.png)\n";
/// What `markmot check` prints of `UNDESCRIBED`, after its path.
const FOUND: &str = "3:1: image-description: the image has no description; fix: write between the \
                     brackets what it shows\n";

#[test]
fn check_prints_a_line_for_each_mistake_and_exits_with_1() {
    let root = folder("check");
    file(&root, "docs/b.md", UNDESCRIBED);
    file(&root, "docs/a.md", UNDESCRIBED);
    file(&root, "docs/c.md", "# C\n");
    // A page two of the paths lead to is checked once.
    let output = check(&["docs/b.md", "docs"], &root);
    assert_eq!(output.status.code(), Some(1));
    let expected = format!("docs/a.md:{FOUND}docs/b.md:{FOUND}");
    assert_eq!(stdout(&output).replace('\\', "/"), expected);
    assert_eq!(stderr(&output), "markmot: 2 mistakes in 3 pages\n");
    assert_eq!(read(&root.join("docs/a.md")), UNDESCRIBED);
}

#[test]
fn check_exits_with_0_when_no_page_has_a_mistake() {
    let root = folder("check-none");
    file(&root, "a.md", UNFORMATTED);
    let output = check(&["."], &root);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout(&output), "");
    assert_eq!(stderr(&output), "markmot: 0 mistakes in 1 page\n");
    let json = check(&["--format", "json", "."], &root);
    assert_eq!(
        (json.status.code(), stdout(&json)),
        (Some(0), "[]\n".to_owned())
    );
}

#[test]
fn check_exits_with_2_when_a_page_cannot_be_read_and_checks_the_others() {
    let root = folder("check-unread");
    file(&root, "a.md", UNDESCRIBED);
    let output = check(&["missing.md", "a.md"], &root);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout(&output), format!("a.md:{FOUND}"));
    let errors = stderr(&output);
    assert!(errors.contains("missing.md: "), "{errors}");
    assert!(
        errors.contains("1 mistake in 1 page, 1 path not checked"),
        "{errors}"
    );
    for wrong in [
        &["-", "a.md"][..],
        &["--format", "xml", "a.md"][..],
        &[][..],
    ] {
        assert_eq!(check(wrong, &root).status.code(), Some(2), "{wrong:?}");
    }
}

#[test]
fn check_prints_its_findings_as_json() {
    let root = folder("check-json");
    file(
        &root,
        "a.md",
        "# A\n\n# \"B\"\n\n<!-- markmot-ignore a\\b -->\n",
    );
    let output = check(&["--format", "json", "a.md"], &root);
    assert_eq!(output.status.code(), Some(1));
    let expected = r#"[
  {"path": "a.md", "line": 3, "column": 1, "name": "one-title", "code": "MD025", "message": "the page has another heading of level 1, on line 1", "fix": "start it with ##, and add a # to each heading of its section"},
  {"path": "a.md", "line": 5, "column": 1, "name": "ignore-unknown", "code": null, "message": "no check is named a\\b", "fix": "write a name that markmot explain lists, such as <!-- markmot-ignore image-description -->"}
]
"#;
    assert_eq!(stdout(&output), expected);
}

#[test]
fn check_reads_the_standard_input() {
    let root = folder("check-pipe");
    let output = feed(&mut markmot(&["check", "-"]), &root, UNDESCRIBED);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout(&output), format!("<stdin>:{FOUND}"));
    assert_eq!(stderr(&output), "");
    file(&root, "markmot.toml", "[check]\ndisable = [\"MD045\"]\n");
    let output = feed(&mut markmot(&["check", "-"]), &root, UNDESCRIBED);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout(&output), "");
}

#[test]
fn a_settings_file_turns_checks_on_and_off() {
    let root = folder("check-settings");
    let text = "![](a.png)\n\n```\nb\n```\n";
    file(&root, "own/a.md", text);
    file(&root, "python/a.md", text);
    file(&root, "neither/a.md", text);
    let table = "enable = [\"MD040\"]\ndisable = [\"image-description\"]\n";
    file(&root, "own/markmot.toml", &format!("[check]\n{table}"));
    let python = format!("[tool.markmot.check]\n{table}");
    file(&root, "python/pyproject.toml", &python);
    let names = |path: &str| {
        let output = check(&[path], &root);
        let lines = stdout(&output);
        let names = lines.lines().filter_map(|line| line.split(": ").nth(1));
        names.map(str::to_owned).collect::<Vec<_>>()
    };
    assert_eq!(names("own"), ["code-language"]);
    assert_eq!(names("python"), ["code-language"]);
    assert_eq!(names("neither"), ["image-description"]);
}

#[test]
fn a_wrong_name_of_a_check_is_an_error_of_the_settings_file() {
    let root = folder("check-wrong-settings");
    let page = file(&root, "a.md", FORMATTED);
    for (table, expected) in [
        (
            "enable = [\"none\"]",
            "markmot.toml:2: no check is named none; markmot explain lists the checks",
        ),
        (
            "enable = [\"MD045\"]\ndisable = [\"image-description\"]",
            "markmot.toml:3: image-description is both enabled and disabled",
        ),
        ("enable = true", "markmot.toml:2: "),
        ("enabled = []", "markmot.toml:2: unknown field"),
    ] {
        file(&root, "markmot.toml", &format!("[check]\n{table}\n"));
        for output in [check(&["a.md"], &root), fmt(&[], &page)] {
            assert_eq!(output.status.code(), Some(2), "{table}");
            let errors = stderr(&output);
            assert!(errors.contains(expected), "{table}: {errors}");
        }
    }
    // A correct `[check]` table does not stop `markmot fmt`.
    file(&root, "markmot.toml", "[check]\nenable = [\"MD040\"]\n");
    assert_eq!(fmt(&[], &page).status.code(), Some(0));
}

/// A page of the site is checked as MkDocs shows it, and the `README.md` beside it as GitHub does.
#[test]
fn a_page_is_checked_as_its_site_shows_it() {
    let root = folder("check-site");
    let text = "See https://example.org/a.\n";
    file(&root, "README.md", text);
    file(&root, "docs/a.md", text);
    file(&root, "pages/a.md", text);
    let checked = |config: &str| {
        file(&root, "mkdocs.yml", config);
        let lines = stdout(&check(&["."], &root)).replace('\\', "/");
        let paths = lines.lines().filter_map(|line| line.split(':').next());
        paths.map(str::to_owned).collect::<Vec<_>>()
    };
    assert_eq!(checked("site_name: a\n"), ["./docs/a.md"]);
    assert_eq!(checked("docs_dir: pages\n"), ["./pages/a.md"]);
    assert_eq!(
        checked("markdown_extensions: [pymdownx.magiclink]\n"),
        Vec::<String>::new()
    );
}

#[test]
fn explain_lists_the_checks_or_describes_one() {
    let root = folder("explain");
    let explain = |arguments: &[&str]| {
        let mut command = markmot(&["explain"]);
        command.args(arguments).current_dir(&root).output().unwrap()
    };
    let list = stdout(&explain(&[]));
    assert!(
        list.contains("\nimage-description  MD045  on      An image has no description\n"),
        "{list}"
    );
    let one = explain(&["image-description"]);
    assert_eq!(one.status.code(), Some(0));
    let text = stdout(&one);
    assert!(
        text.starts_with("image-description (MD045): An image has no description. It is on"),
        "{text}"
    );
    assert!(
        text.contains("With the mistake:\n\n    ![](harbour.png)\n"),
        "{text}"
    );
    assert_eq!(stdout(&explain(&["md045"])), text);
    let unknown = explain(&["none"]);
    assert_eq!(unknown.status.code(), Some(2));
    assert!(stderr(&unknown).contains("no check is named none"));
}

/// `a.md` and `./a.md` are two paths of one page.
#[test]
fn a_page_several_paths_lead_to_is_read_once() {
    let root = folder("paths-of-a-page");
    let page = file(&root, "a.md", UNDESCRIBED);
    let output = check(&["a.md", "."], &root);
    assert_eq!(stdout(&output), format!("a.md:{FOUND}"));
    assert_eq!(stderr(&output), "markmot: 1 mistake in 1 page\n");
    fs::write(&page, UNFORMATTED).unwrap();
    let mut command = command(&["--check", "a.md", "."]);
    let output = command.current_dir(&root).output().unwrap();
    assert_eq!(stdout(&output), "a.md\n");
    assert_eq!(stderr(&output), "markmot: 1 page would change\n");
}

/// What `head -1` does: read a line, then close the output.
#[test]
fn check_stops_without_a_message_when_its_output_is_closed() {
    let root = folder("check-closed-output");
    file(&root, "a.md", &"![](a.png)\n\n".repeat(20_000));
    let mut child = markmot(&["check", "a.md"])
        .current_dir(&root)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert!(line.starts_with("a.md:1:1: image-description: "), "{line}");
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stderr(&output), "");
}
