# Contributing

The best way to help is to send a page that markmot gets wrong. It may render differently
afterwards, change again on a second run, or come out ugly. `markmot check` may also report a
mistake that is not one.


## Report a page

1. Cut the page down to the few lines that still show the problem.
2. Send those lines, the command you ran, what it printed, and the version (`markmot --version`).
3. Say where the page looks wrong: GitHub, GitLab or MkDocs. For MkDocs, add the
   `markdown_extensions` and the `plugins` of your `mkdocs.yml`.

If the page crashes markmot or takes very long, follow [SECURITY.md](SECURITY.md) instead.


## Propose a change

You can send a bug fix directly, with the page it fixes.

Open an issue first if your change affects what markmot writes. Everyone's pages would change with
it. For the same reason, the style has three settings, and no fourth is planned.


## Build and test

You need Rust 1.97 or later, [cargo-nextest](https://nexte.st/) and
[cargo-deny](https://embarkstudios.github.io/cargo-deny/).

```sh
cargo fmt --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo nextest run --workspace --locked
cargo test --doc --locked
cargo deny check
```

[The Python package](docs/python.md) explains how to build and test the package.

After a change to `Cargo.lock`, update `LICENSE-THIRD-PARTY.txt` with
[cargo-about](https://github.com/EmbarkStudios/cargo-about):

```sh
cargo install --locked --features cli --version 0.9.3 cargo-about
cargo fetch --locked
python scripts/licences.py
```


## Add a case

Each test case is a folder in `crates/markmot/tests/fixtures/<kind>/`. Its name says what it shows.

| File          | Content                                              |
|---------------|------------------------------------------------------|
| `input.md`    | A page of a few lines                                |
| `expected.md` | What markmot should write, with the default settings |
| `mkdocs.yml`  | Only if the case needs one                           |

1. Write the files, then run the tests. Your case should fail.
2. Make your change, then run the tests again. They also try the page with other settings, and check
   that a second run changes nothing.
3. Describe the change in `docs/style.md` or `docs/exceptions.md`, and in the changelog, under
   "Unreleased".

A case of `markmot check` is a folder in `crates/markmot/tests/fixtures/check/`:

| File           | Content                                                |
|----------------|--------------------------------------------------------|
| `input.md`     | A page with the mistake, or one that only looks wrong  |
| `expected.txt` | What markmot should print, empty when nothing is wrong |
| `enable.txt`   | The checks that are off by default, one on each line   |
| `mkdocs.yml`   | Only if the case needs one                             |

A false alarm is worse than a missed mistake. When you change a check, add a page that looks wrong
and is not. Its name ends with `-kept`.

The tests do not run MkDocs. If you change how lists or blocks are written, also run
`scripts/render_sweep.py` on a folder of pages. The top of the script explains how.


## Licence

By contributing, you agree that your work is published under both MIT and Apache 2.0.
