#!/usr/bin/env bash
# Builds both applications and puts them in one folder, which is the content of every package.
# Usage: packaging/build.sh <folder>
set -euo pipefail
cd "$(dirname "$0")/.."
folder=$1
extension=
[ "${OS:-}" = Windows_NT ] && extension=.exe
python=$(command -v python3 || command -v python)

cargo build --release --locked --package fileboxer-desktop --package fileboxer-cli
rm -rf "$folder"
mkdir -p "$folder"
cp "${CARGO_TARGET_DIR:-target}/release/fileboxer$extension" "${CARGO_TARGET_DIR:-target}/release/fbox$extension" "$folder"
cp LICENSE "$folder/LICENSE"
"$python" packaging/licences.py > "$folder/THIRD-PARTY-LICENCES.txt"
# fileboxer-shell looks for this file. See PACKAGE_MARKER.
echo "The install package manages the association of .fbox files." > "$folder/installed-package"
