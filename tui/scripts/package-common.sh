#!/bin/sh
# Shared staging and archive layout for release packages.

populate_bundle() (
    bundle=$1
    version=$2
    platform=$3
    shift 3
    stage=$(dirname -- "$bundle")
    mkdir -p "$bundle/licenses"
    case "$platform" in
        windows-*) cp scripts/solidtime.cmd "$bundle/" ;;
        *) install -m 755 scripts/install.sh "$bundle/install.sh" ;;
    esac
    cp README.md "$bundle/"
    printf '%s\n' "$version" > "$bundle/VERSION"
    printf '%s\n' "$platform" > "$bundle/PLATFORM"

    scripts/stage-backend.sh "$bundle/.backend"
    cp "$bundle/.backend/LICENSE" "$bundle/licenses/solidtime-cli.txt"
    cp "$bundle/.backend/node_modules/commander/LICENSE" "$bundle/licenses/commander.txt"

    for target do
        cargo metadata --locked --format-version 1 --filter-platform "$target" > "$stage/cargo-$target.json"
    done
    "${PYTHON:-python3}" - "$bundle/licenses" "$stage"/cargo-*.json <<'PY'
import json
from pathlib import Path
import shutil
import sys

destination = Path(sys.argv[1])
packages = {}
for source in sys.argv[2:]:
    metadata = json.loads(Path(source).read_text())
    resolved = {node["id"] for node in metadata["resolve"]["nodes"]}
    packages.update(
        (package["id"], package) for package in metadata["packages"]
        if package["source"] and package["id"] in resolved
    )
for package in sorted(packages.values(), key=lambda value: (value["name"], value["version"])):
    root = Path(package["manifest_path"]).parent
    folder = destination / f'{package["name"]}-{package["version"]}'
    folder.mkdir()
    files = {
        file for pattern in ("LICENSE*", "COPYING*", "NOTICE*")
        for file in root.glob(pattern) if file.is_file()
    }
    if package["license_file"]:
        files.add(root / package["license_file"])
    for file in sorted(files):
        shutil.copyfile(file, folder / file.name)
    (folder / "package.txt").write_text(
        f'{package["name"]} {package["version"]}\nLicense: {package["license"]}\n',
        encoding="utf-8",
    )
PY
)

archive_bundle() (
    stage=$1
    name=$2
    out=$3
    cd "$stage"
    if [ "${4:-}" = zip ]; then
        archive="$name.zip"
        "${PYTHON:-python3}" -m zipfile -c "$archive" "$name"
    else
        archive="$name.tar.gz"
        COPYFILE_DISABLE=1 tar -czf "$archive" "$name"
    fi
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$archive" > "$archive.sha256"
    else
        shasum -a 256 "$archive" > "$archive.sha256"
    fi
    mv "$archive" "$archive.sha256" "$out/"
    printf '%s\n' "$out/$archive"
)
