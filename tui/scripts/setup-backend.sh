#!/bin/sh
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
source_repo=${1:-"$root/../solidtime-cli"}
destination="$root/.backend"

if [ -e "$destination" ]; then
    printf '%s\n' "Backend already available at $destination"
    exit 0
fi

commit=$(git -C "$source_repo" rev-parse --verify HEAD)
stage=$(mktemp -d "$root/.backend.XXXXXX")
trap 'rm -rf -- "$stage"' EXIT
git -C "$source_repo" archive "$commit" package.json package-lock.json dist > "$stage/backend.tar"
tar -xf "$stage/backend.tar" -C "$stage"
rm -- "$stage/backend.tar"
(
    cd "$stage"
    npm ci --omit=dev --ignore-scripts --no-audit --no-fund --prefer-offline --logs-max=0
    node dist/cli.js --version
)
printf '%s\n' "$commit" > "$stage/source-commit"
mv -n -- "$stage" "$destination"
printf '%s\n' "Backend from $commit available at $destination"
