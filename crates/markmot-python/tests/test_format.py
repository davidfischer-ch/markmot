"""`markmot.format`: the pages of the core's fixtures, the settings and the threads."""

from __future__ import annotations

import enum
import inspect
import itertools
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Any, Final

import pytest

import markmot

#: The pages the core's own tests format, a folder each.
CASES: Final[list[Path]] = sorted(
    page.parent
    for page in (Path(__file__).parents[2] / 'markmot/tests/fixtures').glob('*/*/input.md')
    if page.parts[-3] != 'check'
)

#: A page each setting changes at its default value.
SENSITIVE: Final[str] = f'# A\n\n- {"word " * 40}\n\n## B\n\ntext\n'

#: Blocks of several kinds, repeated into the long pages.
BLOCKS: Final[str] = (
    '## A title\n\n- one *item*\n  - nested, `code`\n\n'
    f'{"A line of prose with a [link](https://example.org). " * 5}\n\n'
    '| a | b |\n|---|---|\n| 1 | 2 |\n\n'
)


class Marker(str, enum.Enum):  # noqa: UP042, its `str()` is not its value
    """The markers of a list, as a caller may hold them."""

    DASH = '-'
    PLUS = '+'


class Count(enum.IntEnum):
    """Numbers, as a caller may hold them."""

    ONE = 1
    TWENTY = 20


def read(path: Path) -> str:
    """Return the text of the file, its line endings kept."""
    return path.read_bytes().decode()


def test_the_installed_wheel_is_the_one_tested() -> None:
    """An import of the sources would leave the wheel untested."""
    assert Path(markmot.__file__).is_relative_to(sys.prefix)
    assert CASES


@pytest.mark.parametrize('case', CASES, ids=lambda case: f'{case.parent.name}/{case.name}')
def test_a_page_formats_as_the_core_does(case: Path) -> None:
    """A page whose Jinja cannot be read is refused, and expected as typed."""
    site = case / 'mkdocs.yml'
    page = read(case / 'input.md')
    try:
        formatted = markmot.format(page, mkdocs=read(site) if site.exists() else None)
    except markmot.RefusedError as refusal:
        assert str(refusal).startswith('its Jinja cannot be read: ')
        formatted = page
    assert formatted == read(case / 'expected.md')


def test_the_defaults_of_the_signature_are_those_of_the_core() -> None:
    """The signature `help()` shows is written by hand, apart from the values the core holds."""
    parameters = inspect.signature(markmot.format).parameters
    assert list(parameters) == [
        'text',
        'line_width',
        'bullet',
        'blank_lines_before_heading',
        'mkdocs',
    ]
    text, *options = parameters.values()
    assert text.default is inspect.Parameter.empty
    assert {option.kind for option in options} == {inspect.Parameter.KEYWORD_ONLY}
    defaults: dict[str, Any] = {option.name: option.default for option in options}
    formatted = markmot.format(SENSITIVE)
    assert markmot.format(SENSITIVE, **defaults) == formatted
    for other in (
        {'line_width': defaults['line_width'] - 5},
        {'line_width': defaults['line_width'] + 5},
        {'bullet': '-'},
        {'blank_lines_before_heading': 1},
    ):
        assert markmot.format(SENSITIVE, **(defaults | other)) != formatted, other


def test_each_setting_changes_the_layout() -> None:
    """An option wired to another setting would pass unseen."""
    page = '# A\n\nb\n\n## C\n\n- one two three four five six\n'
    options = {'line_width': 24, 'bullet': '-', 'blank_lines_before_heading': 1}
    assert markmot.format(page, **options) == (  # type: ignore[arg-type]
        '# A\n\nb\n\n## C\n\n- one two three four\n  five six\n'
    )
    assert markmot.format('a   b\nc\n', line_width=None) == 'a   b\nc\n'


def test_a_member_of_an_enumeration_counts_for_its_value() -> None:
    """The choices of a form are often one."""
    options: dict[str, Any] = {
        'line_width': Count.TWENTY,
        'bullet': Marker.DASH,
        'blank_lines_before_heading': Count.ONE,
    }
    plain = {'line_width': 20, 'bullet': '-', 'blank_lines_before_heading': 1}
    assert markmot.format(SENSITIVE, **options) == markmot.format(SENSITIVE, **plain)  # type: ignore[arg-type]


@pytest.mark.parametrize(
    ('options', 'message'),
    [
        ({'line_width': 19}, 'line_width takes a number from 20 up, or None, not 19'),
        ({'line_width': -1}, 'line_width takes a number from 20 up, or None, not -1'),
        ({'line_width': 10**30}, f'line_width takes a number from 20 up, or None, not {10**30}'),
        ({'line_width': False}, 'line_width takes a number from 20 up, or None, not False'),
        ({'bullet': '+'}, "bullet takes '*' or '-', not '+'"),
        ({'bullet': ''}, "bullet takes '*' or '-', not ''"),
        ({'bullet': Marker.PLUS}, "bullet takes '*' or '-', not <Marker.PLUS: '+'>"),
        ({'bullet': '\ud800'}, "bullet takes '*' or '-', not '\\ud800'"),
        ({'blank_lines_before_heading': 0}, 'blank_lines_before_heading takes 1 or 2, not 0'),
        ({'blank_lines_before_heading': 3}, 'blank_lines_before_heading takes 1 or 2, not 3'),
        ({'blank_lines_before_heading': True}, 'blank_lines_before_heading takes 1 or 2, not True'),
        ({'mkdocs': 'plugins: macros\n'}, 'mkdocs: plugins takes a list of names'),
        ({'mkdocs': 'a: 1\nb: [\n'}, 'mkdocs, line 3: '),
        ({'mkdocs': 'INHERIT: base.yml\n'}, 'mkdocs: INHERIT names another file'),
        ({'mkdocs': 'a: 1\nb: \udfff\n'}, 'mkdocs, line 2: a surrogate alone'),
    ],
)
def test_a_wrong_setting_is_a_value_error(options: dict[str, Any], message: str) -> None:
    """A caller keeping its text on a refusal still learns that a setting is wrong."""
    with pytest.raises(ValueError) as caught:
        markmot.format('a\n', **options)
    assert type(caught.value) is ValueError
    assert str(caught.value).startswith(message)


@pytest.mark.parametrize(
    ('options', 'message'),
    [
        ({'line_width': '80'}, "line_width takes a number from 20 up, or None, not '80'"),
        ({'line_width': 80.0}, 'line_width takes a number from 20 up, or None, not 80.0'),
        ({'bullet': None}, "bullet takes '*' or '-', not None"),
        ({'blank_lines_before_heading': None}, 'blank_lines_before_heading takes 1 or 2, not None'),
        ({'mkdocs': b''}, 'mkdocs takes a str, or None, not bytes'),
        ({'width': 80}, "format() got an unexpected keyword argument 'width'"),
    ],
)
def test_a_setting_of_another_type_is_a_type_error(options: dict[str, Any], message: str) -> None:
    """The message names the argument, as that of a wrong value does."""
    with pytest.raises(TypeError) as caught:
        markmot.format('a\n', **options)
    assert message in str(caught.value)


def test_a_mkdocs_yml_sets_the_extensions_and_the_delimiters() -> None:
    """The body of an admonition is code to a site that reads no admonition."""
    page = '!!! note\n\n    - a   b\n'
    assert markmot.format(page) == '!!! note\n\n    * a b\n'
    assert markmot.format(page, mkdocs='') == page
    site = "plugins: [{macros: {j2_variable_start_string: '[[', j2_variable_end_string: ']]'}}]\n"
    assert markmot.format('a [[ b   c ]] d   e\n', mkdocs=site) == 'a [[ b   c ]] d e\n'


def test_a_text_of_a_megabyte_formats() -> None:
    """The page formatted again stays as it is."""
    page = BLOCKS * (1_000_000 // len(BLOCKS))
    formatted = markmot.format(page)
    assert formatted.count('    * nested, `code`\n') == page.count('nested')
    assert markmot.format(formatted) == formatted


def test_other_threads_run_while_eight_format() -> None:
    """The counting thread never waits as long as a page takes, which it would for the GIL."""
    page = BLOCKS * (2_000_000 // len(BLOCKS))
    done = threading.Event()
    ticks: list[float] = [time.perf_counter()]

    def count() -> None:
        while not done.wait(0.001):
            ticks.append(time.perf_counter())

    def format_timed(_: int) -> tuple[str, float]:
        start = time.perf_counter()
        formatted = markmot.format(page)
        return formatted, time.perf_counter() - start

    counter = threading.Thread(target=count)
    counter.start()
    try:
        with ThreadPoolExecutor(max_workers=8) as pool:
            results = list(pool.map(format_timed, range(8)))
    finally:
        done.set()
        counter.join()
    assert len({formatted for formatted, _ in results}) == 1
    longest_wait = max(after - before for before, after in itertools.pairwise(ticks))
    assert longest_wait < min(duration for _, duration in results) / 2
