"""
Find the Markdown pages `markmot fmt` makes render otherwise under Python-Markdown.

MkDocs renders with Python-Markdown, which the formatter's own check does not cover. For each `.md`
under the roots given, a copy is formatted with the built `markmot fmt` in a temporary directory,
beside the `mkdocs.yml` that covers the page and the files it inherits from, and the original and
the copy are rendered with the `markdown_extensions` of that `mkdocs.yml` (`DEFAULT_EXTENSIONS`
without one). Each page whose HTML differs, its whitespace normalized, is reported with a short
diff. A folder holding an `input.md` and an `expected.md`, a fixture, compares those two instead.
Nothing is written under the roots.

The copies are formatted with the default settings: no `markmot.toml` or `pyproject.toml` is read.
A page that is not UTF-8 text, or whose `mkdocs.yml` this script or `markmot` cannot read, is
skipped and counted.

Three differences pass: a list of single paragraphs gone from loose to tight, a heading's closing
run of `#` read as one once the spaces after it are gone, and a page whose list nesting comes closer
to GitLab's, counted by the tags the two renders differ on.

Python-Markdown itself misreads two constructs, whose pages may be reported though `markmot` keeps
their meaning: a fence whose language holds a comma (```` ```rust,ignore ````), which it reads as
text, and a list nested at two spaces, whose items it reads at one level.

Run from the root of the repository, with a Python holding `markdown`, `pymdown-extensions` and
`pyyaml`, after `cargo build --bins --examples`:

    python scripts/render_sweep.py [--markmot target/debug/markmot] ROOT...
"""

from __future__ import annotations

import argparse
import difflib
import functools
import os
import re
import shutil
import subprocess
import sys
import tempfile
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Final

import markdown
import yaml

#: The extensions a page no `mkdocs.yml` covers is rendered with.
DEFAULT_EXTENSIONS: Final[tuple[str, ...]] = (
    'admonition',
    'pymdownx.details',
    'pymdownx.superfences',
    'attr_list',
    'md_in_html',
    'tables',
    'pymdownx.tabbed',
)

#: Whitespace other than a no-break space (U+00A0, U+2007, U+202F), which is text.
BREAK_SPACE: Final[str] = r'[^\S\N{NO-BREAK SPACE}\N{FIGURE SPACE}\N{NARROW NO-BREAK SPACE}]'

#: The folders a sweep never enters.
SKIPPED: Final[frozenset[str]] = frozenset({'.git', 'node_modules', 'site', 'venv', '.venv'})

#: The files a site is configured in, the first one found in a folder.
CONFIGS: Final[tuple[str, ...]] = ('mkdocs.yml', 'mkdocs.yaml')

#: The files a `mkdocs.yml` inherits from at most, one through the other.
MAX_INHERITED: Final[int] = 10

#: The lines of diff a difference shows at most.
DIFF_LINES: Final[int] = 12

#: An element whose whitespace renders as written.
PRE: Final[re.Pattern[str]] = re.compile(r'(<pre\b.*?</pre>)', re.DOTALL)

#: The formatter, unless `--markmot` gives another.
MARKMOT: Final[Path] = Path(__file__).resolve().parents[1] / 'target/debug/markmot'

#: The program that renders a page as GitLab.
GITLAB: Final[Path] = Path(__file__).resolve().parents[1] / 'target/debug/examples/gitlab_html'

#: A list item holding one paragraph and nothing else.
SINGLE_PARAGRAPH: Final[re.Pattern[str]] = re.compile(
    r'<li><p>((?:(?!</?(?:p|li|ul|ol|pre|blockquote|table|div|h[1-6])\b).)*)</p></li>', re.DOTALL
)

#: The tags of a render's list nesting: lists, items, and the blocks they hold.
NESTING: Final[re.Pattern[str]] = re.compile(r'<(/?(?:ul|ol|li|p|pre|blockquote|table|h[1-6]))\b')

#: The extensions MkDocs loads before the `markdown_extensions` of `mkdocs.yml`, which a later
#: one such as `pymdownx.superfences` overrides.
ALWAYS_LOADED: Final[tuple[str, ...]] = ('toc', 'tables', 'fenced_code')

#: The extension each container's opening reads under.
CONTAINERS: Final[dict[str, str]] = {
    '!!!': 'admonition',
    '???': 'pymdownx.details',
    '===': 'pymdownx.tabbed',
}

#: A hash heading whose closing run of `#` trailing spaces follow: its level and that run.
SPACED_CLOSING: Final[re.Pattern[str]] = re.compile(
    r'^ {0,3}(#{1,6}) .*? (#+)[ \t]+$', re.MULTILINE
)

#: An admonition's, a `pymdownx.details` block's or a content tab's first line, as `markmot fmt`
#: reads one: a tab's whole, `===` alone being a setext underline.
ADMONITION: Final[re.Pattern[str]] = re.compile(
    r'^( *)(?:!!!|\?\?\?\+?|===(?:\+|\+!|!\+|!)? +".*" *$)'
)


class ConfigLoader(yaml.SafeLoader):
    """A safe loader that loads any unknown tag, `!!python/name:` and `!ENV` among them, as
    `None`."""


ConfigLoader.add_multi_constructor('', lambda loader, suffix, node: None)


@dataclass(slots=True)
class Result:
    """What a sweep of one root found, filled in as it runs."""

    pages: int = 0
    changed: int = 0
    skipped: list[str] = field(default_factory=list)
    refused: list[str] = field(default_factory=list)
    differences: list[str] = field(default_factory=list)


class ConfigError(Exception):
    """A `mkdocs.yml` that cannot be read."""


@dataclass(frozen=True, slots=True)
class Site:
    """The `mkdocs.yml` that covers a page, and the folder its search ended at."""

    config: Path
    root: Path


def nearest_site(page: Path) -> Site | None:
    """Return the `mkdocs.yml` in the nearest folder above `page`, the root of the repository the
    last one searched, or that of the file system outside a repository, as `markmot` finds it."""
    found = None
    for folder in page.resolve().parents:
        if found is None:
            found = next((folder / name for name in CONFIGS if (folder / name).is_file()), None)
        if (folder / '.git').exists():
            return Site(found, folder) if found else None
    return Site(found, Path(found.anchor)) if found else None


def merge(parent: Any, child: Any) -> Any:
    """Return `child` over `parent` as MkDocs merges a configuration over the one it inherits from:
    mappings key by key, any other value whole."""
    if not isinstance(parent, dict) or not isinstance(child, dict):
        return child
    return parent | {
        key: merge(parent[key], value) if key in parent else value for key, value in child.items()
    }


@functools.cache
def load(config: Path) -> tuple[dict[str, Any], tuple[Path, ...]]:
    """Return the document of `config` over the ones it inherits from, and the files read, cached
    for the run; raise `ConfigError` when one cannot be read."""
    document: dict[str, Any] = {}
    files: list[Path] = []
    path: Path | None = config
    while path is not None:
        if path in files or len(files) > MAX_INHERITED:
            raise ConfigError(f'{config}: INHERIT makes a cycle or goes too deep')

        files.append(path)
        try:
            read = yaml.load(path.read_text(encoding='utf-8'), Loader=ConfigLoader) or {}
        except (OSError, UnicodeDecodeError, yaml.YAMLError) as error:
            raise ConfigError(f'{path}: {type(error).__name__}') from error

        if not isinstance(read, dict):
            raise ConfigError(f'{path}: not a mapping')

        parent = read.pop('INHERIT', None)
        document = merge(read, document)
        # As MkDocs joins the two, from the folder of a link rather than of its target.
        path = None if parent is None else Path(os.path.normpath(path.parent / str(parent)))
    return document, tuple(files)


@functools.cache
def extensions(config: Path | None) -> tuple[tuple[str, ...], dict[str, dict[str, Any]]]:
    """Return the extensions `config` lists that load, `ALWAYS_LOADED` added, and their settings,
    cached for the run."""
    if config is None:
        return DEFAULT_EXTENSIONS, {}
    listed = load(config)[0].get('markdown_extensions') or []
    entries = [listed] if isinstance(listed, dict) else listed
    names: list[str] = []
    settings: dict[str, dict[str, Any]] = {}
    for entry in entries:
        items = [(entry, {})] if isinstance(entry, str) else list((entry or {}).items())
        for name, options in items:
            options = {key: value for key, value in (options or {}).items() if value is not None}
            for candidate in (options, {}):
                try:
                    markdown.Markdown(extensions=[name], extension_configs={name: candidate})
                # An extension that does not load, whatever it raises, is left out.
                except Exception:  # noqa: BLE001, S112
                    continue
                names.append(name)
                if candidate:
                    settings[name] = candidate
                break
    loaded = [
        name
        for name in ALWAYS_LOADED
        if name not in names and f'markdown.extensions.{name}' not in names
    ]
    return (*loaded, *names), settings


def render(text: str, config: Path | None) -> str:
    """Return the HTML of `text`, its whitespace normalized: each run one space, none around a tag,
    but inside `<pre>`."""
    names, settings = extensions(config)
    return normalize(markdown.markdown(text, extensions=list(names), extension_configs=settings))


def render_gitlab(text: str) -> str:
    """Return the HTML GitLab renders for `text`, as `gitlab_html` reads it, normalized."""
    run = subprocess.run([str(GITLAB)], input=text, capture_output=True, text=True, check=True)
    return normalize(run.stdout)


def normalize(html: str) -> str:
    """Return `html`, its whitespace normalized: each run one space, none around a tag, but inside
    `<pre>`."""
    parts = PRE.split(html)
    for index in range(0, len(parts), 2):
        part = re.sub(f'{BREAK_SPACE}+', ' ', parts[index])
        parts[index] = re.sub(' ?(<[^>]+>) ?', r'\1', part)
    return ''.join(parts)


def tighten(html: str) -> str:
    """Return `html`, each list item holding one paragraph alone holding its text instead."""
    return SINGLE_PARAGRAPH.sub(r'<li>\1</li>', html)


def split_documents(text: str, enabled: tuple[str, ...]) -> list[str]:
    """Return `text`, each admonition or content tab whose extension is `enabled` a line of its
    own, then each one's body, in turn read the same way: the documents whose nesting is compared,
    as the formatter's render check lifts them."""
    lines = text.splitlines()
    outer: list[str] = []
    bodies: list[str] = []
    index = 0
    while index < len(lines):
        found = ADMONITION.match(lines[index])
        if not found or CONTAINERS[lines[index].lstrip()[:3]] not in enabled:
            outer.append(lines[index])
            index += 1
            continue
        indent = found.group(1) + '    '
        end = index + 1
        while end < len(lines) and (lines[end].startswith(indent) or not lines[end].strip()):
            end += 1
        while end > index + 1 and not lines[end - 1].strip():
            end -= 1
        outer.append(f'{found.group(1)}lifted-container')
        bodies.append('\n'.join(line[len(indent) :] for line in lines[index + 1 : end]))
        index = end
    parts = (part for body in bodies for part in split_documents(body, enabled))
    return ['\n'.join(outer) + '\n', *parts]


def nesting(text: str, config: Path | None, gitlab: bool) -> list[list[str]]:
    """Return the list nesting of `text` rendered by Python-Markdown, or by GitLab when `gitlab`,
    one list of tags per document (`split_documents`), each item holding one paragraph read as
    text."""
    read = render_gitlab if gitlab else lambda part: render(part, config)
    enabled = extensions(config)[0]
    return [NESTING.findall(tighten(read(part))) for part in split_documents(text, enabled)]


def count_mismatches(text: str, config: Path | None) -> int:
    """Return the number of tags of the list nesting of `text` that Python-Markdown and GitLab
    render without the other."""
    count = 0
    mkdocs_documents = nesting(text, config, gitlab=False)
    for mkdocs, gitlab in zip(mkdocs_documents, nesting(text, config, gitlab=True), strict=True):
        matcher = difflib.SequenceMatcher(a=mkdocs, b=gitlab, autojunk=False)
        for operation, start, end, other_start, other_end in matcher.get_opcodes():
            if operation != 'equal':
                count += end - start + other_end - other_start
    return count


def strip_closing_runs(original: str, html: str) -> str:
    """Return `html`, the render of `original`, each heading of `original` with spaces after its
    closing run of `#` rendered without that run, as CommonMark readers render it, before its
    `toc` permalink when it has one."""
    at = 0
    for found in SPACED_CLOSING.finditer(original):
        level, run = len(found[1]), re.escape(found[2])
        heading_pattern = re.compile(
            rf'(<h{level}\b[^>]*>(?:(?!</h{level}>).)*?) {run}'
            rf'((?:<a\b[^>]*>(?:(?!</a>).)*</a>)?</h{level}>)',
            re.DOTALL,
        )
        if (match := heading_pattern.search(html, at)) is None:
            continue

        html = html[: match.start()] + match[1] + match[2] + html[match.end() :]
        at = match.start() + len(match[1]) + len(match[2])
    return html


def judge(original: str, formatted: str, config: Path | None) -> str | None:
    """Return the diff of the renders of `original` and `formatted` when they differ otherwise than
    the formatter means to (the module documentation), else `None`."""
    before = strip_closing_runs(original, render(original, config))
    after = render(formatted, config)
    if tighten(before) == tighten(after):
        return None
    if count_mismatches(formatted, config) < count_mismatches(original, config):
        return None
    return difference(before, after)


def difference(before: str, after: str) -> str:
    """Return a short diff of two renders, cut at their tags."""

    def cut(html: str) -> list[str]:
        return re.sub(r'(<[^/][^>]*>)', r'\n\1', html).splitlines()

    lines = list(difflib.unified_diff(cut(before), cut(after), lineterm='', n=1))[2:]
    return '\n'.join(f'    {line[:160]}' for line in lines[:DIFF_LINES])


def pages(root: Path) -> list[Path]:
    """Return the `.md` files under `root`, but in a `SKIPPED` folder."""
    return sorted(
        path
        for path in root.rglob('*.md')
        if not SKIPPED.intersection(path.relative_to(root).parts[:-1])
    )


def sweep_fixtures(root: Path, result: Result) -> None:
    """Compare the render of each fixture's `input.md` and `expected.md` under `root`."""
    for case in sorted({path.parent for path in root.rglob('input.md')}):
        if not (case / 'expected.md').is_file():
            continue
        config = case / 'mkdocs.yml' if (case / 'mkdocs.yml').is_file() else None
        result.pages += 1
        found = judge((case / 'input.md').read_text(), (case / 'expected.md').read_text(), config)
        if found is not None:
            result.differences.append(f'{case}\n{found}')


def copy_page(page: Path, site: Site | None, folder: Path) -> Path:
    """Copy `page` into `folder`, and the files of `site` at the paths they have in its repository;
    return the copy."""
    home = folder
    if site is not None:
        for path in load(site.config)[1]:
            if not path.is_relative_to(site.root):
                raise ConfigError(f'{path}: outside the repository')

            target = folder / path.relative_to(site.root)
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(path, target)
        home = folder / site.config.parent.relative_to(site.root)
    return Path(shutil.copy(page, home / page.name))


def failed_copies(messages: str, temporary: Path) -> dict[str, str]:
    """Return the first of the `messages` of `markmot fmt` that reports a file it cannot read, by
    the folder of `temporary` holding that file."""
    found: dict[str, str] = {}
    pattern = re.compile(rf'markmot: {re.escape(str(temporary))}/([0-9]+)/(.*)')
    for line in messages.splitlines():
        if (match := pattern.match(line)) and not line.endswith('; left as written'):
            found.setdefault(match[1], match[2])
    return found


def sweep(root: Path, markmot: Path, result: Result) -> None:
    """Format a copy of each page under `root` and compare its render with the original's."""
    with tempfile.TemporaryDirectory() as created:
        temporary = Path(created).resolve()
        copies: dict[Path, tuple[Path, Path | None]] = {}
        for index, page in enumerate(pages(root)):
            folder = temporary / str(index)
            (folder / '.git').mkdir(parents=True)
            try:
                page.read_text(encoding='utf-8')
                site = nearest_site(page)
                copy = copy_page(page, site, folder)
            except (OSError, UnicodeDecodeError, ConfigError) as error:
                result.skipped.append(f'{page}: {error}')
                continue

            copies[page] = (copy, site.config if site else None)
        if not copies:
            return
        run = subprocess.run(
            [str(markmot), 'fmt', *(str(copy) for copy, _ in copies.values())],
            capture_output=True,
            text=True,
            check=False,
        )
        failed = failed_copies(run.stderr, temporary)
        if run.returncode not in (0, 1) and not (run.returncode == 2 and failed):
            raise SystemExit(f'{markmot} fmt failed on {root}:\n{run.stderr}')
        by_copy = {str(copy): page for page, (copy, _) in copies.items()}
        for line in run.stderr.splitlines():
            if line.endswith('; left as written'):
                path = line.removeprefix('markmot: ').split(':', 1)[0]
                result.refused.append(f'{by_copy.get(path, path)}: {line.split(": ", 2)[-1]}')
        for page, (copy, config) in copies.items():
            if message := failed.get(copy.relative_to(temporary).parts[0]):
                result.skipped.append(f'{page}: {message}')
                continue

            result.pages += 1
            original, formatted = page.read_text('utf-8'), copy.read_text('utf-8')
            if original == formatted:
                continue
            result.changed += 1
            found = judge(original, formatted, config)
            if found is not None:
                result.differences.append(f'{page}\n{found}')


def main() -> int:
    """Sweep each root and print what it found; exit 1 when a render differs."""
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[1])
    parser.add_argument('roots', nargs='+', type=Path)
    parser.add_argument('--markmot', default=MARKMOT, type=Path)
    arguments = parser.parse_args()
    for root in arguments.roots:
        if not root.is_dir():
            parser.error(f'{root}: not a folder')
    differs = False
    for root in arguments.roots:
        result = Result()
        if any(root.rglob('expected.md')):
            sweep_fixtures(root, result)
        else:
            sweep(root, arguments.markmot, result)
        print(
            f'{root}: {result.pages} pages, {result.changed} changed by markmot, '
            f'{len(result.refused)} left as written, {len(result.skipped)} skipped, '
            f'{len(result.differences)} render differently'
        )
        for skipped in result.skipped:
            print(f'  skipped: {skipped}')
        for refused in result.refused:
            print(f'  left as written: {refused}')
        for found in result.differences:
            print(f'  differs: {found}')
        differs |= bool(result.differences)
    return 1 if differs else 0


if __name__ == '__main__':
    sys.exit(main())
