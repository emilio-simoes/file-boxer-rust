# FileBoxer

A file system that lives in a single file, with optional compression and authenticated encryption.

- **Safe**: AES-256-GCM or ChaCha20-Poly1305. A changed or damaged byte is detected, and a crash never leaves a disk half-written.
- **Compact**: Zstandard or Brotli. The file only takes the space that its contents need.
- **Complete**: transactions, search, recycle bin, backups, defragmentation, progress and cancellation.
- **Portable**: the [format](https://github.com/emilio-simoes/file-boxer-rust/blob/main/docs/disk-format.md) is documented, and the
  [.NET library](https://www.nuget.org/packages/FileBoxer) opens the same disks.

```sh
cargo add fileboxer
```

## Start here

```rust,no_run
use fileboxer::{Compression, DiskOptions, Encryption, VirtualDisk};

fn main() -> fileboxer::Result<()> {
    let options = DiskOptions {
        label: Some("Private".into()),
        compression: Compression::Zstandard,
        encryption: Encryption::Aes256Gcm,
        password: Some("correct horse battery staple".into()),
        ..DiskOptions::default()
    };
    let disk = VirtualDisk::create("private.fbox", &options)?;

    // Paths use "/". Missing directories are created. The content can be anything that implements Read.
    disk.files().write("/Notes/today.txt", "Remember the milk".as_bytes())?;
    println!("{}", disk.files().read_to_string("/Notes/today.txt")?);

    // The disk is closed when it is dropped. To open it again:
    drop(disk);
    let disk = VirtualDisk::open("private.fbox", Some("correct horse battery staple"))?;
    for entry in disk.files().list("/")? {
        println!("{}", entry.path);
    }
    Ok(())
}
```

The operations of a [`VirtualDisk`] are in groups:

| Method | What it does |
|---|---|
| [`files`](https://docs.rs/fileboxer/latest/fileboxer/struct.VirtualDisk.html#method.files) | Creates, reads, writes, moves, copies and deletes files and directories |
| [`transfer`](https://docs.rs/fileboxer/latest/fileboxer/struct.VirtualDisk.html#method.transfer) | Imports from and exports to the computer |
| [`finder`](https://docs.rs/fileboxer/latest/fileboxer/struct.VirtualDisk.html#method.finder) | Searches with wildcards, regular expressions, text or exact names, and filters |
| [`recycle_bin`](https://docs.rs/fileboxer/latest/fileboxer/struct.VirtualDisk.html#method.recycle_bin) | Recycles, restores and deletes |
| [`maintenance`](https://docs.rs/fileboxer/latest/fileboxer/struct.VirtualDisk.html#method.maintenance) | Defragments, verifies, formats and backs up |
| [`begin_transaction`](https://docs.rs/fileboxer/latest/fileboxer/struct.VirtualDisk.html#method.begin_transaction) | Groups changes |
| [`subscribe`](https://docs.rs/fileboxer/latest/fileboxer/struct.VirtualDisk.html#method.subscribe) | Calls a function after each change |

## Several changes at once

Each change is saved on its own. In a transaction they happen together or not at all, which is also much faster for many small changes.

```rust
use fileboxer::VirtualDisk;

fn archive(disk: &VirtualDisk) -> fileboxer::Result<()> {
    let transaction = disk.begin_transaction()?;
    disk.files().copy("/Notes", "/Archive", false)?;
    disk.files().rename("/Notes/today.txt", "yesterday.txt")?;
    // Without this, both changes are undone.
    transaction.commit()
}
```

## Files of the computer

Long operations receive a [`Monitor`], which gives their progress and can cancel them.

```rust
use fileboxer::{CancellationToken, Monitor, TransferOptions, VirtualDisk};

fn import(disk: &VirtualDisk, token: &CancellationToken) -> fileboxer::Result<()> {
    let mut monitor = Monitor::new()
        .on_progress(|progress| println!("{}: {:.0} %", progress.current_item, progress.fraction() * 100.0))
        .cancel_with(token);
    disk.transfer().import(["Documents", "report.pdf"], "/Backup", &TransferOptions::default(), &mut monitor)?;

    disk.transfer().export(["/Backup/report.pdf"], "restored", &TransferOptions::overwriting(), &mut Monitor::new())?;
    Ok(())
}
```

If importing fails or is cancelled, nothing is imported.

## Searching

```rust
use fileboxer::{DateField, DateFilter, Entry, SearchQuery, SizeFilter, VirtualDisk, jiff::civil::date};

fn large_photos(disk: &VirtualDisk) -> fileboxer::Result<Vec<Entry>> {
    let query = SearchQuery::new("*.jpg;*.png")
        .inside("/Photos")?
        .filter(SizeFilter::at_least(1024 * 1024))
        .filter(DateFilter::since(DateField::Modified, date(2026, 1, 1)))
        // Any function can be a filter too.
        .filter(|entry: &Entry| !entry.attributes.read_only);
    disk.finder().find(&query)
}
```

## The recycle bin and backups

```rust
use fileboxer::{Monitor, VirtualDisk, back_up, restore_backup};

fn undo_a_deletion(disk: &VirtualDisk) -> fileboxer::Result<()> {
    let recycled = disk.recycle_bin().recycle("/Notes", false)?;
    disk.recycle_bin().restore(recycled.id)?;
    Ok(())
}

// Neither needs the password: an encrypted disk stays encrypted in its backup.
fn copy_through_a_backup() -> fileboxer::Result<()> {
    back_up("private.fbox", "private.fbak", false, &mut Monitor::new())?;
    restore_backup("private.fbak", "recovered.fbox", false, &mut Monitor::new())
}
```

## Errors

Everything that can fail returns an [`Error`], with a variant for each situation that a program may want to handle:

```rust,no_run
use fileboxer::{Error, VirtualDisk};

fn main() {
    match VirtualDisk::open("private.fbox", None) {
        Ok(disk) => println!("{disk:?}"),
        Err(Error::InvalidPassword { missing: true, .. }) => println!("It needs a password."),
        Err(Error::InvalidPassword { .. }) => println!("The password is wrong."),
        Err(error) => println!("{error}"),
    }
}
```

## Good to know

- A change is on the disk when the method returns. If the process or the computer stops in the middle, the previous state is still there.
- The names, dates and folders are in memory while a disk is open, but not the contents of the files. Listing and searching do not read the
  disk file.
- A disk can be shared between threads, for example in an [`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html). Operations run one at a time, except reading from a
  [`FileReader`]. A disk file can be open once to be changed, or several times with [`open_read_only`](https://docs.rs/fileboxer/latest/fileboxer/struct.VirtualDisk.html#method.open_read_only).
- Files do not have a writer: [`Files::write`] receives the whole content, from any [`Read`](https://doc.rust-lang.org/std/io/trait.Read.html).
- Paths are case-sensitive. Searches are not, unless [`SearchQuery::ignore_case`] is `false`.
- Copies of a file share their contents, so they take almost no space.
- A lost password cannot be recovered.
- It is synchronous. In asynchronous programs, call it from a thread for blocking work.
- The dates are [`jiff`] timestamps and the identifiers are [`uuid`]s. Both crates are exported again by this one.

## Examples

The [examples](https://github.com/emilio-simoes/file-boxer-rust/tree/main/crates/fileboxer/examples) are complete programs:

```sh
cargo run --example quick_start
cargo run --example import -- <disk> <file or folder>...
cargo run --example watch
```

## Versions

It needs Rust 1.95 or later. Requiring a later version of Rust is not a breaking change, but it only happens in minor versions. Disks that
were written by a version can be read by all the later ones.

## Licence

[MIT](https://github.com/emilio-simoes/file-boxer-rust/blob/main/LICENSE)

[`VirtualDisk`]: https://docs.rs/fileboxer/latest/fileboxer/struct.VirtualDisk.html
[`Monitor`]: https://docs.rs/fileboxer/latest/fileboxer/struct.Monitor.html
[`Error`]: https://docs.rs/fileboxer/latest/fileboxer/enum.Error.html
[`FileReader`]: https://docs.rs/fileboxer/latest/fileboxer/struct.FileReader.html
[`Files::write`]: https://docs.rs/fileboxer/latest/fileboxer/struct.Files.html#method.write
[`SearchQuery::ignore_case`]: https://docs.rs/fileboxer/latest/fileboxer/struct.SearchQuery.html#structfield.ignore_case
[`jiff`]: https://docs.rs/jiff
[`uuid`]: https://docs.rs/uuid
