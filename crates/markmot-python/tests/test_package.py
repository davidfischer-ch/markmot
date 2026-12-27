"""What the wheel holds beside the function: its files, its version, its types and its help."""

from __future__ import annotations

import ast
import importlib.metadata
import inspect
import os
import pydoc
import re
import subprocess
import sys
import tomllib
import zipfile
from pathlib import Path
from typing import Any, Final

import markmot

#: The compiled module, as the wheel of each system names it.
EXTENSION: Final[str] = (
    'markmot/_markmot.pyd' if sys.platform == 'win32' else 'markmot/_markmot.abi3.so'
)

#: The root of the repository.
ROOT: Final[Path] = Path(__file__).parents[3]


def workspace_package() -> dict[str, Any]:
    """Return what the crates share, as the manifest of the workspace holds it."""
    manifest = tomllib.loads((ROOT / 'Cargo.toml').read_text(encoding='utf-8'))
    return manifest['workspace']['package']  # type: ignore[no-any-return]


def test_the_wheel_holds_its_own_files_alone_and_no_path_of_its_build() -> None:
    """The name of an account or a stray file would be published with it."""
    paths = [os.fsencode(path) for path in ('/home/', '/root/', Path.home(), ROOT)]
    with zipfile.ZipFile(os.environ['MARKMOT_WHEEL']) as wheel:
        contents = {name: wheel.read(name) for name in wheel.namelist()}
    named = [name for name, content in contents.items() if any(path in content for path in paths)]
    assert named == []
    metadata = f'markmot-{markmot.__version__}.dist-info'
    assert sorted(contents) == [
        f'{metadata}/METADATA',
        f'{metadata}/RECORD',
        f'{metadata}/WHEEL',
        f'{metadata}/entry_points.txt',
        f'{metadata}/licenses/LICENSE-APACHE',
        f'{metadata}/licenses/LICENSE-MIT',
        f'{metadata}/licenses/LICENSE-THIRD-PARTY.txt',
        'markmot/__init__.py',
        EXTENSION,
        'markmot/_markmot.pyi',
        'markmot/py.typed',
    ]


def test_the_version_is_the_one_of_the_crate() -> None:
    """The wheel, the module and the crate move together."""
    assert markmot.__version__ == workspace_package()['version']
    assert importlib.metadata.version('markmot') == markmot.__version__


def test_the_page_of_the_package_links_outside_the_repository() -> None:
    """An index shows the README alone: its links lead to the site and to the repository."""
    repository = workspace_package()['repository']
    site = workspace_package()['homepage']
    metadata = importlib.metadata.metadata('markmot')
    assert metadata.get_all('Project-URL') == [
        f'Documentation, {site}',
        f'Repository, {repository}',
    ]
    page = re.sub(r'(?ms)^```.*?^```$', '', metadata.get_payload())
    links = re.findall(r'\]\(([^)\s]+)\)', page) + re.findall(r'(?m)^\[[^\]]+\]: (\S+)$', page)
    assert [link for link in links if not link.startswith(('https://', '#'))] == []
    files = [link.removeprefix(f'{repository}/blob/main/') for link in links if repository in link]
    pages = [link.removeprefix(site).strip('/') for link in links if link.startswith(site)]
    assert files
    assert pages
    files += [f'docs/{page}.md' for page in pages]
    assert [file for file in files if not (ROOT / file).is_file()] == []


def test_an_isolated_subinterpreter_gets_an_import_error() -> None:
    """The process goes on, the module in use in the main interpreter."""
    done = subprocess.run(
        [
            sys.executable,
            '-c',
            'import markmot\n'
            'from concurrent import interpreters\n'
            'try:\n'
            "    interpreters.create().exec('import markmot')\n"
            'except interpreters.ExecutionFailed as error:\n'
            '    print(error.excinfo.type.__name__, markmot.format("- a\\n"), end="")\n',
        ],
        capture_output=True,
        check=False,
        text=True,
    )
    assert (done.returncode, done.stdout) == (0, 'ImportError * a\n'), done.stderr


def test_the_help_shows_the_signature_and_what_is_raised() -> None:
    """A reader at the prompt has no other page open."""
    signature = inspect.signature(markmot.format)
    assert str(signature) == (
        "(text, *, line_width=100, bullet='*', blank_lines_before_heading=2, mkdocs=None)"
    )
    shown = pydoc.render_doc(markmot.format, renderer=pydoc.plaintext)
    for part in ('blank_lines_before_heading=2', '`mkdocs.yml`', 'Raise `RefusedError`'):
        assert part in shown


def test_the_stub_holds_the_docstrings_of_the_module() -> None:
    """An editor reads the stub, and `help()` the module."""
    stub = Path(markmot.__file__).with_name('_markmot.pyi').read_text()
    documented = {
        node.name: ast.get_docstring(node)
        for node in ast.parse(stub).body
        if isinstance(node, ast.FunctionDef | ast.ClassDef)
    }
    assert documented['format'] == inspect.getdoc(markmot.format)
    assert documented['RefusedError'] == inspect.getdoc(markmot.RefusedError)


def test_the_types_pass_the_checker(tmp_path: Path) -> None:
    """Mypy reads the installed stub, on a file that uses it and against the module."""
    cache = f'--cache-dir={tmp_path}'
    use = Path(__file__).with_name('typed_use.py')
    for command in (['mypy', '--strict', cache, str(use)], ['mypy.stubtest', 'markmot']):
        done = subprocess.run(
            [sys.executable, '-m', *command],
            cwd=tmp_path,
            capture_output=True,
            check=False,
            text=True,
        )
        assert done.returncode == 0, done.stdout + done.stderr
