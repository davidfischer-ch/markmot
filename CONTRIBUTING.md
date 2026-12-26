# Contributing

The most useful contribution is a page: one that renders otherwise once formatted, that a second run
changes again, or that is laid out in a way no author would write.


## Report a page

1. Cut the page down to the few lines that still show the problem.
2. Give those lines in a fence, the command, its output, and the version (`markmot --version`).
3. Say which renderer reads them otherwise: GitHub, GitLab, CommonMark or MkDocs.
   For MkDocs, add the `markdown_extensions` and the `plugins` of the `mkdocs.yml`.

A page that crashes the formatter, or takes it far longer than its length explains, goes through
[SECURITY.md](SECURITY.md) instead.


## Propose a change

Open an issue before you write one that changes the output. The style is one opinion, with three
settings and no fourth planned: a change to it rewrites the pages of everyone who uses it.

A correction needs no issue. Send it with the page it corrects.


## Build and test

It takes Rust 1.97 or later, [cargo-nextest](https://nexte.st/) and
[cargo-deny](https://embarkstudios.github.io/cargo-deny/).

```sh
cargo fmt --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo nextest run --workspace --locked
cargo test --doc --locked
cargo deny check
```

The README gives the commands of the Python package.


## Add a case

Each behaviour is a folder of `crates/markmot/tests/fixtures/<kind>/`, named for what it shows:

| File          | Holds                                                    |
|---------------|----------------------------------------------------------|
| `input.md`    | The page as typed, a few lines long                      |
| `expected.md` | What `markmot fmt` writes with the defaults              |
| `mkdocs.yml`  | How the site reads the page, when the case depends on it |

1. Write both pages by hand, then run the tests: the case fails before the change it covers.
2. Make the change. The tests format each page under the other settings as well, several widths
   among them, and check that it renders the same and that a second run changes nothing.
3. Describe the behaviour in `docs/style.md`, and in the changelog under "Unreleased".

The check covers no Python-Markdown. After a change to lists or blocks, run
`scripts/render_sweep.py` on a folder of pages you know: its first lines tell how.


## Licence

A contribution is under both licences of the project, MIT and Apache 2.0, with no other condition.
