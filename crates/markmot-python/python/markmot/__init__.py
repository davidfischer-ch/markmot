"""
A Markdown formatter that leaves a page untouched when its render would change.

`format` returns a page laid out anew, and raises `RefusedError` for a page to be kept as typed.
"""

from ._markmot import RefusedError, __version__, format

__all__ = ['RefusedError', '__version__', 'format']
