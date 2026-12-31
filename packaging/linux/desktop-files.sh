#!/usr/bin/env bash
# Creates the files that integrate the application with Linux desktops.
# Usage: packaging/linux/desktop-files.sh <identifier> <command> <folder>
set -euo pipefail
cd "$(dirname "$0")/../.."
id=$1
command=$2
folder=$3
version=$(packaging/version.sh)
# Nothing is committed in the folder of a source package, which has its own date.
date=${RELEASE_DATE:-$(git log -1 --format=%cs)}

fill() {
  mkdir -p "$(dirname "$2")"
  sed -e "s|@ID@|$id|g" -e "s|@COMMAND@|$command|g" -e "s|@VERSION@|$version|g" -e "s|@DATE@|$date|g" "$1" > "$2"
}

fill packaging/linux/application.desktop "$folder/applications/$id.desktop"
fill packaging/linux/metainfo.xml "$folder/metainfo/$id.metainfo.xml"
fill packaging/linux/mime.xml "$folder/mime/packages/$id.xml"
install -Dm644 crates/fileboxer-desktop/assets/fileboxer.svg "$folder/icons/hicolor/scalable/apps/$id.svg"
install -Dm644 crates/fileboxer-desktop/assets/fileboxer.png "$folder/icons/hicolor/256x256/apps/$id.png"
