#!/usr/bin/env bash
# Creates the macOS package in artifacts/packages. It only works on macOS, with the command line tools of Xcode.
set -euo pipefail
cd "$(dirname "$0")/../.."
version=$(packaging/version.sh)
work=artifacts/macos
root=$work/root
bundle=$root/Applications/FileBoxer.app
# The oldest macOS where the applications work. The compiler reads this variable.
export MACOSX_DEPLOYMENT_TARGET=11.0

rm -rf "$work"
packaging/build.sh "$bundle/Contents/MacOS"

icons=$work/FileBoxer.iconset
mkdir -p "$icons" "$bundle/Contents/Resources"
for size in 16 32 128 256 512; do
  sips -z $size $size packaging/macos/icon.png --out "$icons/icon_${size}x$size.png" > /dev/null
  sips -z $((size * 2)) $((size * 2)) packaging/macos/icon.png --out "$icons/icon_${size}x$size@2x.png" > /dev/null
done
iconutil --convert icns --output "$bundle/Contents/Resources/FileBoxer.icns" "$icons"

sed -e "s|@VERSION@|$version|" -e "s|@MINIMUM@|$MACOSX_DEPLOYMENT_TARGET|" packaging/macos/Info.plist > "$bundle/Contents/Info.plist"
plutil -lint "$bundle/Contents/Info.plist"

# This signature has no identity, but Macs with Apple processors do not run programs without one.
codesign --force --deep --sign - "$bundle"

mkdir -p "$root/usr/local/bin" artifacts/packages
ln -s /Applications/FileBoxer.app/Contents/MacOS/fbox "$root/usr/local/bin/fbox"

# Without this, the installer updates any other copy of the application that it finds, instead of the one in /Applications.
pkgbuild --analyze --root "$root" "$work/components.plist"
plutil -replace 0.BundleIsRelocatable -bool NO "$work/components.plist"
pkgbuild --root "$root" --component-plist "$work/components.plist" --identifier io.github.emilio-simoes.FileBoxer \
  --version "$version" --install-location / "artifacts/packages/fileboxer-$version-macos-arm64.pkg"
