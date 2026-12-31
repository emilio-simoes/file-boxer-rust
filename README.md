# FileBoxer

[![Build](https://github.com/emilio-simoes/file-boxer-rust/actions/workflows/build.yml/badge.svg?branch=main)](https://github.com/emilio-simoes/file-boxer-rust/actions/workflows/build.yml)
[![crates.io](https://img.shields.io/crates/v/fileboxer)](https://crates.io/crates/fileboxer)
[![Documentation](https://img.shields.io/docsrs/fileboxer)](https://docs.rs/fileboxer)
[![Licence: MIT](https://img.shields.io/github/license/emilio-simoes/file-boxer-rust)](LICENSE)

Keeps files in virtual disks: single files that hold a compressed and encrypted file system. There is a desktop application, a command line tool
and a Rust library, and the first two are built on the third.

This is the reference implementation. The [.NET one](https://github.com/emilio-simoes/file-boxer-dotnet) does the same, and opens the same disks:
their [format](docs/disk-format.md) does not depend on the language.

![The window of FileBoxer, with the folders and files of a disk](docs/images/main.png)

- **Safe**: AES-256-GCM or ChaCha20-Poly1305. A changed or damaged byte is detected, and a crash never leaves a disk half-written.
- **Compact**: Zstandard or Brotli. The disk only takes the space that its contents need.
- **Complete**: recycle bin, search, backups, defragmentation, attributes, drag and drop, moving files between disks.
- **In your language**: English, Portuguese, French and Spanish.

## Install it

The [releases](https://github.com/emilio-simoes/file-boxer-rust/releases) have packages for Windows, Linux and macOS, with the desktop application
and the command line. They are not signed, so [read how to install them](docs/install.md).

To use the library in a project:

```sh
cargo add fileboxer
```

## Use it

```sh
export FILEBOXER_PASSWORD=...
fbox create private.fbox --encryption Aes256Gcm --compression Zstandard
fbox add private.fbox ~/Documents
fbox find private.fbox "*.pdf" --json
```

The desktop application is in the menu of the system, and opens the disks that are double-clicked.

## Work on it

It needs [Rust](https://rustup.rs) 1.100 or later. On Debian and Ubuntu, the desktop application also needs these packages:

```sh
sudo apt install libfontconfig-dev libwayland-dev libxcb1-dev libxkbcommon-x11-dev
```

```sh
cargo run --package fileboxer-desktop            # the desktop application
cargo run --package fileboxer-cli -- --help      # the command line
cargo test --workspace
```

Set `FILEBOXER_SCREENSHOTS` to an existing folder when testing to get an image of every window in every language.

| Document | About |
|---|---|
| [docs.rs/fileboxer](https://docs.rs/fileboxer) | Using the library |
| [docs/install.md](docs/install.md) | Installing the packages on each system |
| [docs/cli.md](docs/cli.md) | The command line: scripts, passwords, exit codes |
| [docs/architecture.md](docs/architecture.md) | The crates and why they are organised this way |
| [docs/disk-format.md](docs/disk-format.md) | The format of a virtual disk, byte by byte |
| [docs/publishing.md](docs/publishing.md) | Making a release, and publishing it in crates.io and the stores |

### Adding a language

1. Copy `crates/fileboxer-desktop/src/texts/en.json` to `<language>.json`, and translate it.
2. Add the language to `Language` in `crates/fileboxer-desktop/src/texts.rs`. The compiler shows what is missing.
3. Run the tests, which check that no text or placeholder is missing.

## Licence

[MIT](LICENSE)
