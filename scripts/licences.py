"""
Write the licences of the crates the command and the Python extension are linked with.

`LICENSE-THIRD-PARTY.txt` holds the text of each, with its copyright notice, under the names of the
crates it covers: their licences ask for it beside a compiled copy. The wheel and the source
packages take the file along.

The crates are those of `Cargo.lock` the features shipped link on Linux, without the ones that only
run at build time, macros included. Their licences are read by cargo-about, as `about.toml` sets it,
from the sources cargo has downloaded: no network is used.

Run from the root of the repository, with cargo-about, after `cargo fetch --locked`:

    cargo install --locked --features cli --version 0.9.3 cargo-about
    python scripts/licences.py            # write the file
    python scripts/licences.py --check    # exit with 1 when it is behind the lock file
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
import tomllib
from pathlib import Path
from typing import Any, Final

#: The root of the repository.
ROOT: Final[Path] = Path(__file__).resolve().parents[1]

#: The file written.
NOTICES: Final[Path] = ROOT / 'LICENSE-THIRD-PARTY.txt'

#: The crate that links all the others: the extension, which holds the command.
MANIFEST: Final[Path] = ROOT / 'crates/markmot-python/Cargo.toml'

#: What stands for a name in the text of a licence no copy of was found.
BLANKS: Final[tuple[str, ...]] = ('<year>', '<owner>', '<copyright holders>', '[year]', '[yyyy]')

#: The line between two licences.
RULE: Final[str] = '-' * 80

#: The first lines of the file.
HEADER: Final[str] = """\
The licences of the crates markmot is linked with.

Written by scripts/licences.py. markmot itself is under LICENSE-MIT or LICENSE-APACHE.
"""


def cargo(*arguments: str) -> str:
    """Return what the cargo command `arguments` prints."""
    done = subprocess.run(
        ['cargo', *arguments, '--locked', '--offline', '--manifest-path', str(MANIFEST)],
        stdout=subprocess.PIPE,
        check=True,
        text=True,
    )
    return done.stdout


def linked() -> set[tuple[str, str]]:
    """Return the name and the version of each crate linked, the ones of the workspace aside."""
    targets = tomllib.loads((ROOT / 'about.toml').read_text())['targets']
    tree = cargo(
        'tree',
        '--edges=normal,no-proc-macro',
        '--prefix=none',
        '--format={p}',
        *(f'--target={target}' for target in targets),
    )
    crates = set()
    for line in tree.splitlines():
        if not line or f'({ROOT}' in line:
            continue
        name, version, *_ = line.split()
        crates.add((name, version.removeprefix('v')))
    return crates


def notices() -> str:
    """Return the text of the file."""
    crates = linked()
    about = json.loads(cargo('about', 'generate', '--format=json', '--fail'))
    sections = []
    covered = set()
    for licence in about['licenses']:
        users = {used_by(user) for user in licence['used_by']} & crates
        if not users:
            continue
        covered |= users
        names = '\n'.join(f'{name} {version}' for name, version in sorted(users))
        text = '\n'.join(line.rstrip() for line in licence['text'].strip().splitlines())
        if any(blank in text for blank in BLANKS) and licence['source_path'] is None:
            sys.exit(f'no copy of its licence found in: {names}')
        sections.append(f'{names}\n\n{licence["name"]}\n\n{text}\n')
    if missing := crates - covered:
        sys.exit(f'no licence found for: {sorted(missing)}')
    return f'\n{RULE}\n\n'.join([HEADER, *sorted(sections)])


def used_by(user: dict[str, Any]) -> tuple[str, str]:
    """Return the name and the version of the crate `user`, as cargo-about gives it."""
    return user['crate']['name'], user['crate']['version']


def main() -> int:
    """Write the file, or check it, and return the exit code."""
    parser = argparse.ArgumentParser(description=__doc__.strip().splitlines()[0])
    parser.add_argument('--check', action='store_true', help='write nothing')
    arguments = parser.parse_args()
    text = notices()
    if not arguments.check:
        NOTICES.write_text(text)
        return 0
    if NOTICES.exists() and NOTICES.read_text() == text:
        return 0
    print(f'{NOTICES.name} is behind Cargo.lock: run python scripts/licences.py', file=sys.stderr)
    return 1


if __name__ == '__main__':
    sys.exit(main())
