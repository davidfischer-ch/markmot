#!/usr/bin/env sh
# The tests of the Python package: the wheel, then the source distribution.
#
#   sh scripts/test_wheel.sh target/wheels/<wheel> [pytest arguments]
#
# Each is installed in an environment made for the run. The source distribution is built from a copy
# of the sources with a stray file in each folder, which it leaves out, and is compiled to be
# installed. It takes uv, Rust, and Python 3.14 or later.

set -eu

MARKMOT_WHEEL=$(realpath "$1")
export MARKMOT_WHEEL
shift
cd "$(dirname "$0")/.."

work=$(mktemp -d)
trap 'rm -rf "${work}"' EXIT

uv venv --quiet --python '>=3.14' "${work}/wheel"
uv pip install --quiet --python "${work}/wheel/bin/python" "${MARKMOT_WHEEL}" --group test
export PYTHONDONTWRITEBYTECODE=1
"${work}/wheel/bin/ruff" check crates/markmot-python scripts
"${work}/wheel/bin/ruff" format --check crates/markmot-python
"${work}/wheel/bin/pytest" -p no:cacheprovider crates/markmot-python/tests "$@"

sources="${work}/markmot"
mkdir "${sources}"
cp -R Cargo.toml Cargo.lock LICENSE-* README.md pyproject.toml crates "${sources}"
find "${sources}" -type d -exec touch '{}/stray.txt' ';'
uv build --quiet --sdist --python "${work}/wheel/bin/python" --out-dir "${work}" "${sources}"
tar -tzf "${work}"/markmot-*.tar.gz | sort | tee "${work}/files"
if grep stray "${work}/files"; then
    echo "the source distribution holds files it does not list" >&2
    exit 1
fi

# Compiled where the other builds are, the dependencies of an earlier run serve again.
export CARGO_TARGET_DIR="${PWD}/target"
uv venv --quiet --python '>=3.14' "${work}/sdist"
uv pip install --quiet --python "${work}/sdist/bin/python" "${work}"/markmot-*.tar.gz
printf -- '- a\n' | "${work}/sdist/bin/markmot" fmt - | grep -qxF '* a'
