#!/usr/bin/env bash
# Creates the Flatpak bundle in artifacts/packages. It needs flatpak-builder and the Flathub repository, which has the runtime.
# Usage: packaging/flatpak/build.sh [<folder that packaging/build.sh created>]
set -euo pipefail
cd "$(dirname "$0")/../.."
id=io.github.emilio_simoes.FileBoxer
version=$(packaging/version.sh)

rm -rf artifacts/flatpak
mkdir -p artifacts/flatpak/files artifacts/packages
if [ $# -gt 0 ]; then
  cp -R "$1" artifacts/flatpak/files/app
else
  packaging/build.sh artifacts/flatpak/files/app
fi
packaging/linux/desktop-files.sh "$id" fileboxer artifacts/flatpak/files/share
flatpak-builder --user --install-deps-from=flathub --state-dir=artifacts/flatpak/state --repo=artifacts/flatpak/repository \
  artifacts/flatpak/build "packaging/flatpak/$id.yaml"
flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo \
  artifacts/flatpak/repository "artifacts/packages/fileboxer-$version-linux-x64.flatpak" "$id"
