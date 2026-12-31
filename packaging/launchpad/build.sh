#!/usr/bin/env bash
# Creates a source package in artifacts/launchpad, which Launchpad builds. It needs dpkg-dev, curl and Cargo.
# Usage: packaging/launchpad/build.sh <series> <version of Ubuntu> [<revision>]
# For example: packaging/launchpad/build.sh resolute 26.04
set -euo pipefail
cd "$(dirname "$0")/../.."
series=$1
ubuntu=$2
revision=${3:-1}
version=$(packaging/version.sh)
work=$PWD/artifacts/launchpad
source=$work/fileboxer-$version
original=$work/fileboxer_$version.orig.tar.xz
toolchain=$work/fileboxer_$version.orig-rust.tar.xz
# The desktop application needs a later Rust than the ones of Ubuntu, so the source package includes the official one.
rust=1.101.0

mkdir -p "$work"
rm -rf "$source"
# Launchpad only accepts one original file for each version, so the other series use the same.
if [ ! -f "$original" ]; then
  mkdir "$source"
  git ls-files --cached --others --exclude-standard -z | xargs -0 cp --parents -t "$source"
  mkdir "$source/.cargo"
  (cd "$source" && packaging/launchpad/vendor.py vendor > .cargo/config.toml)
  tar --sort=name --owner=0 --group=0 --numeric-owner -C "$work" -c "fileboxer-$version" | xz -T0 -6 > "$original.part"
  mv "$original.part" "$original"
  rm -rf "$source"
fi
if [ ! -f "$toolchain" ]; then
  rm -rf "$work/rust" "$work/download"
  mkdir "$work/rust" "$work/download"
  for part in rustc cargo rust-std; do
    name=$part-$rust-x86_64-unknown-linux-gnu
    (cd "$work/download" && curl -fsSLO "https://static.rust-lang.org/dist/$name.tar.xz" \
      && curl -fsSL "https://static.rust-lang.org/dist/$name.tar.xz.sha256" | sha256sum --check --quiet && tar -xf "$name.tar.xz")
    "$work/download/$name/install.sh" --prefix="$work/rust" --disable-ldconfig > /dev/null
  done
  rm -rf "$work/rust/share/doc" "$work/rust/share/man" "$work/download"
  tar --sort=name --owner=0 --group=0 --numeric-owner -C "$work" -c rust | xz -T0 -6 > "$toolchain.part"
  mv "$toolchain.part" "$toolchain"
  rm -rf "$work/rust"
fi
tar -xf "$original" -C "$work"
mkdir "$source/rust"
tar -xf "$toolchain" -C "$source/rust" --strip-components=1
cp -R packaging/launchpad/debian "$source/debian"
cat > "$source/debian/changelog" << END
fileboxer ($version-0ppa$revision~ubuntu$ubuntu.1) $series; urgency=medium

  * Version $version. See https://github.com/emilio-simoes/file-boxer-rust/releases

 -- ${DEBFULLNAME:-Emílio Simões} <${DEBEMAIL:-emilio-simoes@users.noreply.github.com}>  $(date -R)
END
(cd "$source" && dpkg-buildpackage --build=source --no-check-builddeps --no-pre-clean -sa --unsigned-source --unsigned-changes)
rm -rf "$source"
echo "Next: debsign $work/fileboxer_$version-0ppa$revision~ubuntu$ubuntu.1_source.changes"
