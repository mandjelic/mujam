#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Puts the packages that Tauri has made into dist/, each with its checksum.
set -euo pipefail
cd "$(dirname "$0")/.."

rm -rf dist
mkdir dist
shopt -s nullglob
packages=(target/release/bundle/{deb/*.deb,rpm/*.rpm,appimage/*.AppImage,nsis/*-setup.exe})
if [[ ${#packages[@]} -eq 0 ]]; then
    echo "There are no packages in target/release/bundle." >&2
    exit 1
fi
for package in "${packages[@]}"; do
    cp "$package" dist/
done
cd dist
for package in *; do
    sha256sum "$package" > "$package.sha256"
done
ls -l
