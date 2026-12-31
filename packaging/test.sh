#!/usr/bin/env bash
# Checks an installed package: writes a disk, reads it, and starts the desktop application.
# Usage: packaging/test.sh <fbox command> [<desktop command>]
# The commands may have arguments, such as "flatpak run <identifier>".
set -euo pipefail
read -ra fbox <<< "$1"
read -ra desktop <<< "${2:-}"

# Snaps cannot see the temporary folder, nor hidden files.
folder=$(mktemp -d "$HOME/fileboxer-test-XXXXXX")
trap 'rm -rf "$folder"' EXIT
export FILEBOXER_PASSWORD=test
# Git Bash would change this path of the disk into one of Windows.
export MSYS2_ARG_CONV_EXCL=/file.txt

"${fbox[@]}" --version
echo "The contents of a file" > "$folder/file.txt"
for compression in Zstandard Brotli; do
  disk=$folder/$compression.fbox
  "${fbox[@]}" create "$disk" --encryption Aes256Gcm --compression "$compression"
  "${fbox[@]}" add "$disk" "$folder/file.txt"
  mkdir "$folder/$compression"
  "${fbox[@]}" extract "$disk" /file.txt --output "$folder/$compression"
  cmp "$folder/file.txt" "$folder/$compression/file.txt"
done

if [ ${#desktop[@]} -gt 0 ]; then
  "${desktop[@]}" > "$folder/desktop.log" 2>&1 &
  process=$!
  sleep 10
  if ! kill -0 "$process" 2> /dev/null; then
    cat "$folder/desktop.log"
    echo "The desktop application did not stay open." >&2
    exit 1
  fi
  kill "$process"
  wait "$process" 2> /dev/null || true
fi
echo "The package works."
