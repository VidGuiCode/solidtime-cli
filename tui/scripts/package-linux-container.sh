#!/bin/sh
set -eu

if [ "$#" -ne 2 ]; then
    printf '%s\n' 'Usage: package-linux-container.sh <linux/amd64|linux/arm64> <output-dir>' >&2
    exit 2
fi

case "$1" in
    linux/amd64 | linux/arm64) platform=$1 ;;
    *) printf '%s\n' "Unsupported platform: $1" >&2; exit 2 ;;
esac

repo=$(CDPATH='' cd -- "$(dirname -- "$0")/../.." && pwd -P)
commit=$(git -C "$repo" rev-parse HEAD)
mkdir -p "$2"
out=$(CDPATH='' cd -- "$2" && pwd -P)

docker run --rm --platform "$platform" \
    --mount "type=bind,source=$repo,target=/checkout,readonly" \
    --mount "type=bind,source=$out,target=/packages" \
    rust:alpine sh -ec '
        apk add --no-cache build-base binutils git nodejs npm python3
        git -c safe.directory=/checkout clone --no-local /checkout /work
        cd /work
        git checkout --detach "$1"
        npm ci --ignore-scripts --no-audit --no-fund
        ./tui/scripts/package-linux.sh /packages
    ' sh "$commit"
