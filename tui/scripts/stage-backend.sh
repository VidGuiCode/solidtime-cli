#!/bin/sh
set -eu

if [ "$#" -ne 1 ]; then
    printf '%s\n' 'Usage: stage-backend.sh <new-backend-directory>' >&2
    exit 2
fi

repo=$(CDPATH='' cd -- "$(dirname -- "$0")/../.." && pwd -P)
mkdir -- "$1"
destination=$(CDPATH='' cd -- "$1" && pwd -P)

cd "$repo"
# Compile in the bundle so stale files in the checkout's dist cannot ship.
npm run build -- --outDir "$destination/dist"
chmod +x "$destination/dist/cli.js"
cp package.json package-lock.json LICENSE "$destination/"
git rev-parse HEAD > "$destination/source-commit"

cd "$destination"
npm ci --omit=dev --ignore-scripts --no-audit --no-fund --prefer-offline
node dist/cli.js --version
