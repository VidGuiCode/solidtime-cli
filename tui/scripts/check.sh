#!/bin/sh
set -eu

repo=$(CDPATH='' cd -- "$(dirname -- "$0")/../.." && pwd -P)
cd "$repo"

cargo fmt --manifest-path tui/Cargo.toml --check
cargo clippy --manifest-path tui/Cargo.toml --locked --all-targets -- -D warnings
cargo test --manifest-path tui/Cargo.toml --locked

stage=$(mktemp -d "${TMPDIR:-/tmp}/solidtime-tui-check.XXXXXX")
trap 'rm -rf -- "$stage"' EXIT

# Put the binary and backend in the same layout as a release archive.
target_dir=${CARGO_TARGET_DIR:-"$repo/tui/target"}
cargo build --manifest-path tui/Cargo.toml --locked --target-dir "$target_dir"
install -m 755 "$target_dir/debug/solidtime-tui" "$stage/solidtime-tui"
tui/scripts/stage-backend.sh "$stage/.backend"
ln -s .backend/dist/cli.js "$stage/solidtime"
SOLIDTIME_TUI_TEST_BIN="$stage/solidtime-tui" \
    ./node_modules/.bin/vitest run --config tui/tests/vitest.config.ts
