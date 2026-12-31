# Security

## Reporting a problem

Please do not open a public issue or pull request for a security problem. [Report it privately](https://github.com/emilio-simoes/file-boxer-rust/security/advisories/new)
instead, so that it can be fixed before everybody knows about it.

Say which version and operating system you use, what an attacker could do, and how to reproduce it. If a disk is needed, create one for the report: never
send a disk with your own files, or a password that you use.

## Versions

Only the latest version gets fixes. They are published as a new version in the [releases](https://github.com/emilio-simoes/file-boxer-rust/releases) and
on crates.io.

## What is a security problem

For example:

- Reading or changing an encrypted disk without its password.
- A change to the contents of an encrypted disk that is not detected.
- A disk that writes files outside the chosen folder when it is extracted, or runs code when it is opened.

These are not:

- Anybody can read or change a disk without encryption. Its checksums only detect accidents. Encryption is chosen when a disk is created.
- A lost password cannot be recovered.
- Windows and macOS show a warning because the install packages are not signed. [How to install them](docs/install.md) explains how to check the files.
