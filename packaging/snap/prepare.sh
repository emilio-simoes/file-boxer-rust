#!/usr/bin/env bash
# Prepares artifacts/snap, where snapcraft creates the package.
# Usage: packaging/snap/prepare.sh [<folder that packaging/build.sh created>]
set -euo pipefail
cd "$(dirname "$0")/../.."
rm -rf artifacts/snap
mkdir -p artifacts/snap/files artifacts/snap/snap
if [ $# -gt 0 ]; then
  cp -R "$1" artifacts/snap/files/app
else
  packaging/build.sh artifacts/snap/files/app
fi
packaging/linux/desktop-files.sh fileboxer fileboxer artifacts/snap/files/share
# shellcheck disable=SC2016 # snapd replaces the variable
sed -i 's|^Icon=.*|Icon=${SNAP}/share/icons/hicolor/256x256/apps/fileboxer.png|' \
  artifacts/snap/files/share/applications/fileboxer.desktop
packaging/version.sh > artifacts/snap/files/version
cp packaging/snap/snapcraft.yaml artifacts/snap/snap/snapcraft.yaml
