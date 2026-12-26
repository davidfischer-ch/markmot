"""The command `markmot` the wheel installs."""

from __future__ import annotations

import contextlib
import os
import signal
import subprocess
import sys
from pathlib import Path
from typing import Final

import pytest

import markmot

#: The command, beside the interpreter the wheel is installed for.
COMMAND: Final[Path] = Path(sys.executable).with_name('markmot')

NEEDS_SIGINT: Final[pytest.MarkDecorator] = pytest.mark.skipif(
    sys.platform == 'win32',
    reason='Windows sends no SIGINT to a process',
)


def run(
    *arguments: str | bytes,
    page: bytes = b'',
    folder: Path | None = None,
) -> subprocess.CompletedProcess[bytes]:
    """Return the run of the command on `arguments`, `page` its standard input."""
    return subprocess.run(
        [COMMAND, *arguments],
        input=page,
        cwd=folder,
        capture_output=True,
        check=False,
    )


def test_the_command_states_its_name_and_the_version_of_the_module() -> None:
    """Both come from one build."""
    assert run('--version').stdout.decode() == f'markmot {markmot.__version__}\n'
    assert b'Usage: markmot fmt' in run('fmt', '--help').stdout


def test_the_command_formats_a_page_of_the_standard_input(tmp_path: Path) -> None:
    """The output ends on a line feed, whether or not the page does."""
    for page in (b'- a   b\n', b'- a   b'):
        done = run('fmt', '-', page=page, folder=tmp_path)
        assert (done.returncode, done.stdout, done.stderr) == (0, b'* a b\n', b'')


def test_the_command_ends_on_the_exit_codes_of_the_crate(tmp_path: Path) -> None:
    """0, 1 and 2 mean what `docs/command.md` lists, for a wrong argument too."""
    # Linux names a file in any bytes, macOS and Windows in Unicode alone.
    name = os.fsdecode(b'caf\xe9.md') if sys.platform == 'linux' else 'caf\xe9.md'
    page = tmp_path / name
    page.write_text('- a\n')
    assert run('fmt', '--check', os.fsencode(page)).returncode == 1
    assert run('fmt', os.fsencode(page)).returncode == 0
    assert page.read_text() == '* a\n'
    assert run('fmt', '--check', os.fsencode(page)).returncode == 0
    assert run('fmt', str(tmp_path / 'absent.md')).returncode == 2
    wrong = run('fmt', '--line-width', '3', '-')
    assert wrong.returncode == 2
    assert b'line-width takes a number from 20 up' in wrong.stderr


def interrupt(command: list[str | Path]) -> int:
    """Return the exit code of `command`, interrupted while it reads its standard input."""
    with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL) as process:
        assert process.stdin is not None
        # Past the size of a pipe: the write returns once the command reads, its run started.
        process.stdin.write(b'a\n' * 200_000)
        process.stdin.flush()
        process.send_signal(signal.SIGINT)
        with contextlib.suppress(BrokenPipeError):
            process.stdin.close()
        return process.wait(timeout=30)


@NEEDS_SIGINT
def test_an_interrupt_ends_the_command_at_once() -> None:
    """Python alone would wait for the end of the run."""
    assert interrupt([COMMAND, 'fmt', '-']) == -signal.SIGINT


@NEEDS_SIGINT
def test_an_interrupt_the_caller_ignores_stays_ignored() -> None:
    """A shell starts its background jobs so: an interrupt meant for another leaves them."""
    assert interrupt(['sh', '-c', 'trap "" INT; exec "$0" fmt -', COMMAND]) == 0
