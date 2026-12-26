"""Uses of the module mypy accepts, and others it rejects: an unused `ignore` is an error."""

from __future__ import annotations

from typing import assert_type

import markmot

assert_type(markmot.__version__, str)


def save(text: str) -> str:
    """Return the text formatted, or as typed when it is refused."""
    try:
        return assert_type(markmot.format(text, line_width=None, bullet='-', mkdocs=''), str)
    except markmot.RefusedError as refusal:
        assert_type(refusal.line, int | None)
        return text


def misuse() -> None:
    """Hold the calls the stub rejects."""
    markmot.format(b'a')  # type: ignore[arg-type]
    markmot.format('a', 80)  # type: ignore[call-arg]
    markmot.format('a', bullet='+')  # type: ignore[arg-type]
    markmot.format('a', blank_lines_before_heading=3)  # type: ignore[arg-type]
