#!/bin/sh
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd -P)
cli_checkout=${1:-"$root/../solidtime-cli"}
out=${2:-"$root/target/packages"}
. "$root/scripts/package-common.sh"

[ "$(uname -s)" = Darwin ] || { printf '%s\n' "Build this package on macOS." >&2; exit 1; }
git -C "$cli_checkout" cat-file -e "$cli_commit^{commit}"
cli_checkout=$(CDPATH='' cd -- "$cli_checkout" && pwd -P)
mkdir -p "$out"
out=$(CDPATH='' cd -- "$out" && pwd -P)
cd "$root"
target_dir=${CARGO_TARGET_DIR:-"$root/target"}
export MACOSX_DEPLOYMENT_TARGET=12.0
for target in aarch64-apple-darwin x86_64-apple-darwin; do
    cargo build --release --locked --target-dir "$target_dir" --target "$target"
done

arm="$target_dir/aarch64-apple-darwin/release/solidtime-tui"
intel="$target_dir/x86_64-apple-darwin/release/solidtime-tui"
case "$(uname -m)" in
    arm64) host_binary=$arm ;;
    x86_64) host_binary=$intel ;;
    *) printf '%s\n' "Unsupported macOS build architecture." >&2; exit 1 ;;
esac
version=$("$host_binary" --version)
version=${version#solidtime-tui }
name="solidtime-tui-v$version-macos-universal"
stage=$(mktemp -d "$out/.package.XXXXXX")
trap 'rm -rf -- "$stage"' EXIT
bundle="$stage/$name"
mkdir -p "$bundle"
xcrun lipo -create "$arm" "$intel" -output "$bundle/solidtime-tui"
codesign --force --sign - "$bundle/solidtime-tui"
codesign --verify --strict --all-architectures "$bundle/solidtime-tui"
case "$(xcrun lipo -archs "$bundle/solidtime-tui")" in
    "arm64 x86_64"|"x86_64 arm64") ;;
    *) printf '%s\n' "The release must contain Apple Silicon and Intel slices." >&2; exit 1 ;;
esac
populate_bundle "$bundle" "$cli_checkout" "$version" macos-universal aarch64-apple-darwin x86_64-apple-darwin
archive_bundle "$stage" "$name" "$out"
