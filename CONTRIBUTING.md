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

After a change to the VS Code extension, follow [its section](#the-vs-code-extension) too.

After a change to `Cargo.lock`, update `LICENSE-THIRD-PARTY.txt` with
[cargo-about](https://github.com/EmbarkStudios/cargo-about):

```sh
cargo install --locked --features cli --version 0.9.3 cargo-about
cargo fetch --locked
python scripts/licences.py
```


## The site

[The site](https://davidfischer-ch.github.io/markmot/) is made of `README.md` and `docs/`, with
MkDocs. You need Python 3.14. This shows it on your computer, at the address it prints:

```sh
pip install --require-hashes -r requirements.docs.txt
mkdocs serve
```

Before you send a change, run `mkdocs build --strict`. It stops at a broken link between two pages
of `docs/`, but does not check the links that start with `https://`. In `README.md`, link to the
pages of the site, because crates.io and PyPI also show that file.


## The VS Code extension

It is in `editors/vscode`, and you need Node.js 24.5 or later. Run this in that folder:

```sh
cargo build --release --locked -p markmot
npm ci --ignore-scripts
npm run check
npm run lint
npm run package -- ../../target/release/markmot linux-x64
npm test
```

* Replace `linux-x64` with your platform: `linux-arm64`, `darwin-x64`, `darwin-arm64` or
  `win32-x64`. On Windows, the program is `markmot.exe`.
* `npm run package` writes `markmot-<platform>.vsix`, with the program inside.
* `npm test` downloads VS Code, installs this package in it, and tests it. It opens windows.
  On Linux without a screen, run `xvfb-run npm test`.
* `VSCODE_VERSION=1.91.0 npm test` tests the oldest version of VS Code the extension supports.

The crate and the extension have the same version. For the extension, run
`npm version <version> --no-git-tag-version`.


## Publish a version

A tag such as `0.1.0` starts `.github/workflows/release.yml`. It publishes the Python package to
PyPI, the crate to crates.io, and the extension to the Visual Studio Marketplace.
A version on PyPI or crates.io is there for good: you can only hide it from new installations.

These have to exist before the first tag:

* On PyPI, a [trusted publisher] for the repository, the workflow `release.yml` and the environment
  `pypi`.
* On crates.io, a token that can publish the crate. It is the secret `CARGO_REGISTRY_TOKEN` of the
  environment `crates-io` on GitHub.
* On the Marketplace, the publisher `davidfischer-ch`, with a [Trusted Publishing policy].
  The policy names the repository, the workflow `release.yml` and the environment `marketplace`.
* On GitHub, the environments `pypi`, `crates-io` and `marketplace`, limited to the tags `[0-9]*`.

The workflow can also publish to [Open VSX](https://open-vsx.org/), where VSCodium finds its
extensions. This is off until these exist:

* On Open VSX, an account that has [signed the Publisher Agreement][Open VSX]. The workflow creates
  the namespace `davidfischer-ch`.
* On GitHub, the environment `open-vsx`, limited to the same tags. Its secret `OVSX_PAT` holds the
  token of Open VSX.
* On GitHub, the variable `OPEN_VSX` of the repository, with the value `true`.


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
   "Unreleased". Add this heading at the top if it is not there.

A case of `markmot check` is a folder in `crates/markmot/tests/fixtures/check/`:

| File           | Content                                                |
|----------------|--------------------------------------------------------|
| `input.md`     | A page with the mistake, or one that only looks wrong  |
| `expected.txt` | What markmot should print, empty when nothing is wrong |
| `enable.txt`   | The checks that are off by default, one on each line   |
| `mkdocs.yml`   | Only if the case needs one                             |
| `markmot.toml` | The settings of a check that needs some                |

A `markmot.toml` replaces `enable.txt`: the test then runs the command.

A case that needs several files is a folder in `crates/markmot/tests/fixtures/repository/`.
It is a small repository: the test checks all its pages and its `mkdocs.yml`. `expected.txt` holds
what markmot should print for all of them.

A false alarm is worse than a missed mistake. When you change a check, add a page that looks wrong
and is not. Its name ends with `-kept`.

The tests do not run MkDocs. If you change how lists or blocks are written, also run
`scripts/render_sweep.py` on a folder of pages. The top of the script explains how.


## Licence

By contributing, you agree that your work is published under both MIT and Apache 2.0.

[Open VSX]: https://github.com/eclipse/openvsx/wiki/Publishing-Extensions
[Trusted Publishing policy]: https://code.visualstudio.com/api/working-with-extensions/publishing-extension
[trusted publisher]: https://docs.pypi.org/trusted-publishers/
