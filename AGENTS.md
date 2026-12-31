# Instructions for coding agents

FileBoxer keeps files in virtual disks: a library, a command line (`fbox`) and a desktop application with GPUI. This is the reference implementation.

Read [docs/architecture.md](docs/architecture.md) before changing the structure, and [docs/disk-format.md](docs/disk-format.md) before changing
what is written to a disk.

## Commands

```sh
cargo test --workspace                                         # everything
cargo test -p fileboxer                                        # one crate
cargo test -p fileboxer-desktop --test interaction <name>      # one test
cargo clippy --workspace --all-targets
cargo fmt --all
```

After changing a view, set `FILEBOXER_SCREENSHOTS` to an existing folder, run `cargo test -p fileboxer-desktop --test screenshots` and look at the images.

## Boundaries

- `crates/fileboxer` does not write to the console and knows nothing about the interfaces. Only what its users need is `pub`, and it is documented.
- It is published in crates.io, so changing what is public can break other people's code. Say so when a change does it.
- The models of the application do not use controls. They ask for dialogs and file pickers through the `Dialogs` trait.
- Changes to the user's desktop, such as file associations, belong in `crates/fileboxer-shell`.

## The disk format

It is a contract: implementations in other languages must read the same disks.

- Do not change what is written to a disk or a backup unless the task asks for it.
- If it changes, update `docs/disk-format.md` in the same commit, and ask whether the version of the format must change.
- Data read from a disk is not trusted. Validate it, and return an `Error`. It must never cause a panic.

## Conventions

- Unsafe code is not allowed, and the warnings of clippy are errors in the Build workflow.
- Names of tests are sentences: `disks_with_an_unknown_version_are_rejected`.
- Texts of the application go in all the `crates/fileboxer-desktop/src/texts/*.json` files. Tests fail if one is missing or unused.
- Documentation is short and in plain British English. Update it together with the behaviour that it describes.
- Do not write anything for Flathub: see [docs/publishing.md](docs/publishing.md#flathub).
