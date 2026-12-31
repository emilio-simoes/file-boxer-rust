#!/usr/bin/env bash
# Creates the MSI package in artifacts/packages. It only works on Windows, with Git Bash and the .NET SDK, which WiX needs.
set -euo pipefail
cd "$(dirname "$0")/../.."
version=$(packaging/version.sh)
# The applications do not need the Visual C++ runtime to be installed.
export RUSTFLAGS="${RUSTFLAGS:-} -C target-feature=+crt-static"
packaging/build.sh artifacts/windows/app
dotnet build packaging/windows/FileBoxer.Installer.wixproj --configuration Release --output artifacts/windows/installer \
  -p:Version="$version" -p:Application="$(cygpath -w "$PWD/artifacts/windows/app")"
mkdir -p artifacts/packages
cp "artifacts/windows/installer/fileboxer-$version-windows-x64.msi" artifacts/packages/
