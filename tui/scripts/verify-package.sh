#!/bin/sh
set -eu

if [ "$#" -ne 1 ]; then
    printf '%s\n' 'Usage: verify-package.sh <dashboard-archive.tar.gz>' >&2
    exit 2
fi

repo=$(CDPATH='' cd -- "$(dirname -- "$0")/../.." && pwd -P)
archive_dir=$(CDPATH='' cd -- "$(dirname -- "$1")" && pwd -P)
archive=$(basename -- "$1")
case "$archive" in
    solidtime-tui-v*.tar.gz) ;;
    *) printf '%s\n' "Unexpected dashboard archive name: $archive" >&2; exit 2 ;;
esac

(
    cd "$archive_dir"
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum -c "$archive.sha256"
    else
        shasum -a 256 -c "$archive.sha256"
    fi
)

stage=$(mktemp -d "${TMPDIR:-/tmp}/solidtime-tui-package-check.XXXXXX")
trap 'rm -rf -- "$stage"' EXIT
tar -xzf "$archive_dir/$archive" -C "$stage"
bundle="$stage/${archive%.tar.gz}"
if [ "$(cat "$bundle/.backend/source-commit")" != "$(git -C "$repo" rev-parse HEAD)" ]; then
    printf '%s\n' 'The archive was built from a different commit.' >&2
    exit 1
fi
if [ "$(uname -s)" = Darwin ]; then
    codesign --verify --strict --all-architectures "$bundle/solidtime-tui"
fi

mkdir "$stage/home"
install_archive() {
    env -i PATH="$PATH" HOME="$stage/home" TMPDIR="$stage/home" \
        SOLIDTIME_TUI_PREFIX="$stage/installed" "$bundle/install.sh"
}
install_archive
tui_link=$(readlink "$stage/installed/bin/solidtime-tui")
cli_link=$(readlink "$stage/installed/bin/solidtime")
install_archive
test "$(readlink "$stage/installed/bin/solidtime-tui")" = "$tui_link"
test "$(readlink "$stage/installed/bin/solidtime")" = "$cli_link"

cd "$repo"
env -i PATH="$PATH" HOME="$stage/home" TMPDIR="$stage/home" CI=true \
    SOLIDTIME_TUI_TEST_BIN="$stage/installed/bin/solidtime-tui" \
    ./node_modules/.bin/vitest run --config tui/tests/vitest.config.ts
