#!/usr/bin/env bash
# Creates the deb and rpm packages in artifacts/packages. It needs nFPM: https://nfpm.goreleaser.com
# Usage: packaging/linux/build.sh [<folder that packaging/build.sh created>]
set -euo pipefail
cd "$(dirname "$0")/../.."
VERSION=$(packaging/version.sh)
export VERSION

rm -rf artifacts/linux
mkdir -p artifacts/linux artifacts/packages
if [ $# -gt 0 ]; then
  cp -R "$1" artifacts/linux/app
else
  packaging/build.sh artifacts/linux/app
fi
packaging/linux/desktop-files.sh io.github.emilio_simoes.FileBoxer fileboxer artifacts/linux/share
for format in deb rpm; do
  nfpm package --config packaging/linux/nfpm.yaml --packager "$format" \
    --target "artifacts/packages/fileboxer-$VERSION-linux-x64.$format"
done
