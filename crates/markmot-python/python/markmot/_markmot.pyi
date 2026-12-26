from typing import Literal

__all__ = ['RefusedError', '__version__', 'format', 'run_command']

__version__: str

class RefusedError(ValueError):
    """
    A text to be kept as typed: formatting it would change its render, or it cannot be read.

    `line` is the line at fault, counted from 1, or None when it is not known.
    """

    line: int | None

def format(
    text: str,
    *,
    line_width: int | None = 100,
    bullet: Literal['*', '-'] = '*',
    blank_lines_before_heading: Literal[1, 2] = 2,
    mkdocs: str | None = None,
) -> str:
    """
    Return `text`, a Markdown page, laid out anew: it renders the same as before.

    * `line_width`: the characters a line of prose holds at most, from 20 up, or None to keep the
      lines of each paragraph as typed.
    * `bullet`: the marker of unordered lists, `*` or `-`.
    * `blank_lines_before_heading`: the blank lines above a heading of level 1 or 2, 1 or 2.
    * `mkdocs`: the text of a `mkdocs.yml`, whose extensions and Jinja delimiters are then those
      of the page. No file is read: the text of one that inherits from another is an error.

    Raise `RefusedError`, a `ValueError`, for a text to be kept as typed, and `ValueError` for a
    setting that is wrong. The other threads run while the text is formatted.
    """

def run_command() -> int: ...
