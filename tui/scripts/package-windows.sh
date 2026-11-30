#!/bin/sh
set -eu

case "$(uname -s):$(uname -m)" in
    MINGW*:x86_64 | MSYS*:x86_64) ;;
    *) printf '%s\n' 'Build this package in Git Bash on Windows x64.' >&2; exit 1 ;;
esac

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd -P)
out=${1:-"$root/target/packages"}
. "$root/scripts/package-common.sh"
mkdir -p "$out"
out=$(CDPATH='' cd -- "$out" && pwd -P)
cd "$root"
target=x86_64-pc-windows-msvc
target_dir=${CARGO_TARGET_DIR:-"$root/target"}
export PYTHON=${PYTHON:-python}
CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS="-C target-feature=+crt-static" \
    cargo build --release --locked --target-dir "$target_dir" --target "$target"
binary="$target_dir/$target/release/solidtime-tui.exe"

version=$("$binary" --version)
version=${version#solidtime-tui }
platform=windows-x86_64
name="solidtime-tui-v$version-$platform"
stage=$(mktemp -d "$out/.package.XXXXXX")
trap 'rm -rf -- "$stage"' EXIT
bundle="$stage/$name"
mkdir -p "$bundle"
cp "$binary" "$bundle/"
populate_bundle "$bundle" "$version" "$platform" "$target"
archive_bundle "$stage" "$name" "$out" zip
