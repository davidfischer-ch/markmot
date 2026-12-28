# The Python package

`markmot.format` formats a string inside your process. It starts no command, and reads or writes no
file.


## Install

You need Python 3.14 or later:

```sh
pip install markmot
```

This installs the command `markmot` too.

On Alpine Linux and on Windows on ARM, `pip` compiles markmot, and needs Rust 1.97 or later.


## Format a text

```python
import markmot


def formatted(text: str) -> str:
    """Return the text to save: formatted, or as typed when markmot refuses it."""
    try:
        return markmot.format(text)
    except markmot.RefusedError as refusal:
        print(f'line {refusal.line}: {refusal}')
        return text
```

| Argument                     | Values                                            | Default |
|------------------------------|---------------------------------------------------|---------|
| `line_width`                 | 20 or more; `None` keeps the line breaks as typed | `100`   |
| `bullet`                     | `'*'` or `'-'`                                    | `'*'`   |
| `blank_lines_before_heading` | `1` or `2`                                        | `2`     |
| `mkdocs`                     | The content of a `mkdocs.yml`, as a string        | `None`  |

Give these arguments by name. `markmot.toml` is not read.


## Errors

* **`markmot.RefusedError`**: the text cannot be formatted safely. Keep it as it is.
  `line` is the line of the problem, or `None` when it is not known. It is a subclass of
  `ValueError`.
* **`ValueError`**: a setting or the `mkdocs.yml` is wrong.
* **`TypeError`**: an argument has the wrong type, such as `line_width='80'`.

If the formatter itself crashes, you get a `RefusedError` too. Python keeps running, and the details
are printed on standard error.


## Speed

| Text   | Typed by hand | Already formatted |
|--------|---------------|-------------------|
| 2 kB   | 0.3 ms        | 0.07 ms           |
| 100 kB | 15 ms         | 3 ms              |
| 1 MB   | 115 ms        | 20 ms             |

These are median times on one core of an Intel Core i9-13900HX. The text is this project's own
documentation, repeated.


## Texts from strangers

Set a maximum size, and check it before you call markmot. 1 MB is reasonable.

We tried some thirty texts of 1 MB, most of them written to be slow. The slowest took 3.4 s, and the
largest needed 460 MB of memory. markmot refuses a text that would take much more work than that.
It also refuses a text that would become longer than ten times its size plus 64 kB.


## Threads

Other Python threads keep running while markmot formats. Subinterpreters are not supported:
importing markmot in one raises an `ImportError`.


## Build the wheel

One wheel works on Python 3.14 and later, except the free-threaded builds. You need
[maturin](https://www.maturin.rs/) to build it and [uv](https://docs.astral.sh/uv/) to test it:

```sh
pip install "maturin[zig]"
export RUSTFLAGS="--remap-path-prefix=${HOME}="
maturin build --zig --compatibility manylinux_2_17
sh scripts/test_wheel.sh target/wheels/markmot-*.whl
```

The second line keeps the path of your home folder out of the wheel.
