#!/bin/sh
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd -P)
cli_checkout=${1:-"$root/../solidtime-cli"}
out=${2:-"$root/target/packages"}
. "$root/scripts/package-common.sh"

[ "$(uname -s)" = Linux ] || { printf '%s\n' "Build this package on Linux." >&2; exit 1; }
arch=$(uname -m)
case "$arch" in
    x86_64|aarch64) ;;
    *) printf '%s\n' "Unsupported Linux build architecture." >&2; exit 1 ;;
esac
git -C "$cli_checkout" cat-file -e "$cli_commit^{commit}"
cli_checkout=$(CDPATH='' cd -- "$cli_checkout" && pwd -P)
mkdir -p "$out"
out=$(CDPATH='' cd -- "$out" && pwd -P)
cd "$root"

target="$arch-unknown-linux-musl"
target_dir=${CARGO_TARGET_DIR:-"$root/target"}
cargo build --release --locked --target-dir "$target_dir" --target "$target"
binary="$target_dir/$target/release/solidtime-tui"
headers=$(readelf -lW "$binary")
dynamic=$(readelf -dW "$binary")
case "$headers$dynamic" in
    *INTERP*|*NEEDED*) printf '%s\n' "The Linux binary must be statically linked." >&2; exit 1 ;;
esac

version=$("$binary" --version)
version=${version#solidtime-tui }
platform="linux-$arch"
name="solidtime-tui-v$version-$platform"
stage=$(mktemp -d "$out/.package.XXXXXX")
trap 'rm -rf -- "$stage"' EXIT
bundle="$stage/$name"
mkdir -p "$bundle"
install -m 755 "$binary" "$bundle/solidtime-tui"
populate_bundle "$bundle" "$cli_checkout" "$version" "$platform" "$target"
archive_bundle "$stage" "$name" "$out"
