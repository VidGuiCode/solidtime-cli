#!/bin/sh
set -eu

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

root=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd -P)
[ -x "$root/solidtime-tui" ] && [ -x "$root/.backend/dist/cli.js" ] &&
    [ -f "$root/VERSION" ] && [ -f "$root/PLATFORM" ] ||
    fail "Run install.sh from the extracted release."
platform=$(cat "$root/PLATFORM")
case "$platform:$(uname -s):$(uname -m)" in
    macos-universal:Darwin:arm64|macos-universal:Darwin:x86_64) ;;
    linux-aarch64:Linux:aarch64|linux-x86_64:Linux:x86_64) ;;
    *) fail "This package is for $platform. Download the matching archive for this system." ;;
esac
command -v node >/dev/null 2>&1 || fail "Install Node.js 20.10 or later and run install.sh again."
node -e 'const [major, minor] = process.versions.node.split(".").map(Number); process.exit(major > 20 || (major === 20 && minor >= 10) ? 0 : 1)' ||
    fail "Install Node.js 20.10 or later and run install.sh again."

version=$(cat "$root/VERSION")
case "$version" in
    ''|*[!a-zA-Z0-9._-]*) fail "Invalid release version." ;;
esac
[ "$("$root/solidtime-tui" --version)" = "solidtime-tui $version" ] ||
    fail "The executable does not match this release."
node "$root/.backend/dist/cli.js" --version >/dev/null

prefix=${SOLIDTIME_TUI_PREFIX:-"$HOME/.local"}
case "$prefix" in
    /*) ;;
    *) fail "SOLIDTIME_TUI_PREFIX must be an absolute path." ;;
esac
mkdir -p "$prefix/bin" "$prefix/lib/solidtime-tui"
prefix=$(CDPATH='' cd -- "$prefix" && pwd -P)
launcher="$prefix/bin/solidtime-tui"
installed=
if [ -e "$launcher" ] || [ -L "$launcher" ]; then
    [ -L "$launcher" ] || fail "A different command already exists at $launcher."
    existing=$(readlink "$launcher")
    case "$existing" in
        ../lib/solidtime-tui/v*/solidtime-tui) installed="$prefix/bin/$existing" ;;
        *) fail "A different command already exists at $launcher." ;;
    esac
fi

if [ -n "$installed" ] &&
    cmp -s "$installed" "$root/solidtime-tui" &&
    diff -qr "$(dirname -- "$installed")/.backend" "$root/.backend" >/dev/null; then
    printf '%s\n' "solidtime-tui $version is already installed at $launcher"
else
    dest=$(mktemp -d "$prefix/lib/solidtime-tui/v$version.XXXXXX")
    link="../lib/solidtime-tui/${dest##*/}/solidtime-tui"
    staging=
    cleanup() {
        if [ -n "$staging" ]; then
            rm -rf -- "$staging"
        fi
        if [ "$(readlink "$launcher" 2>/dev/null || true)" != "$link" ]; then
            rm -rf -- "$dest"
        fi
    }
    trap cleanup EXIT
    install -m 755 "$root/solidtime-tui" "$dest/solidtime-tui"
    cp -R "$root/.backend" "$root/licenses" "$dest/"
    staging=$(mktemp -d "$prefix/bin/.solidtime-tui.XXXXXX")
    ln -s "$link" "$staging/solidtime-tui"
    mv -f "$staging/solidtime-tui" "$launcher"
    printf '%s\n' "Installed solidtime-tui $version at $launcher"
fi

cli_launcher="$prefix/bin/solidtime"
tui_link=$(readlink "$launcher")
cli_link="${tui_link%/*}/.backend/dist/cli.js"
existing_cli=$(readlink "$cli_launcher" 2>/dev/null || true)
case "$existing_cli" in
    ../lib/solidtime-tui/v*/.backend/dist/cli.js)
        if [ "$existing_cli" != "$cli_link" ]; then
            (
                staging=$(mktemp -d "$prefix/bin/.solidtime.XXXXXX")
                trap 'rm -rf -- "$staging"' EXIT
                ln -s "$cli_link" "$staging/solidtime"
                mv -f "$staging/solidtime" "$cli_launcher"
            )
        fi
        ;;
    *)
        if [ ! -e "$cli_launcher" ] && [ ! -L "$cli_launcher" ]; then
            ln -s "$cli_link" "$cli_launcher"
        fi
        ;;
esac

if [ "$(readlink "$cli_launcher" 2>/dev/null || true)" = "$cli_link" ]; then
    if [ "$(command -v solidtime || true)" = "$cli_launcher" ]; then
        printf '%s\n' "Run: solidtime dashboard"
    else
        printf 'Run: "%s" dashboard (or put %s first on PATH)\n' "$cli_launcher" "$prefix/bin"
    fi
else
    printf 'The existing CLI at %s was kept. Use an updated CLI with solidtime dashboard, or run "%s".\n' "$cli_launcher" "$launcher"
fi
