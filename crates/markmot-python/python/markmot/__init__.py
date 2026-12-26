"""
A Markdown formatter that does not change how your pages render.

`format` returns the formatted text. It raises `RefusedError` when the text must be kept as it is.
"""

from ._markmot import RefusedError, __version__, format

__all__ = ['RefusedError', '__version__', 'format']
