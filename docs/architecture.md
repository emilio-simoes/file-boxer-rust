# Architecture

FileBoxer is a library, and two programs that use it: a command line and a desktop application. This document explains how they are organised, how a
change travels through the code, and where to add things. The bytes of a virtual disk are in [disk-format.md](disk-format.md).

- [The crates](#the-crates)
- [The library](#the-library)
- [How it works](#how-it-works)
- [Errors](#errors)
- [The command line](#the-command-line)
- [The desktop application](#the-desktop-application)
- [The tests](#the-tests)
- [The install packages](#the-install-packages)
- [How to add something](#how-to-add-something)
- [Decisions](#decisions)

## The crates

```
crates/
  fileboxer/           the library: everything about virtual disks
  fileboxer-shell/     opens .fbox files with the application (Linux and Windows)
  fileboxer-cli/       fbox, the command line
  fileboxer-desktop/   the application, with GPUI
packaging/             the install packages of each operating system
```

```mermaid
flowchart TD
    D[fileboxer-desktop<br>GPUI] --> L[fileboxer<br>the library]
    D --> S[fileboxer-shell<br>file associations]
    C[fileboxer-cli<br>clap] --> L
    C --> S
```

The arrows only go down. The library knows nothing about the interfaces and does not write to the console. It is the only crate in crates.io.

`fileboxer-shell` is separate because it changes the settings of the user's desktop, which a library must not do. It does not support macOS, where
only packages can associate files. Versions, lints and dependencies that several crates share are in the `Cargo.toml` of the workspace.

## The library

`VirtualDisk` is the entrance. It gives access to groups of operations, which only borrow it:

```mermaid
flowchart TD
    V[VirtualDisk] --> F[Files] & R[RecycleBin] & T[Transfer] & Q[Finder] & M[Maintenance]
    F & R & T & Q & M --> S[Session<br>state, lock and saving]
    S --> X[Node<br>the tree of entries]
    S --> B[blob<br>contents in clusters]
    S --> A[allocator<br>free space]
    B --> K[block<br>one block]
    K --> Z[compression]
    K --> P[security<br>encryption or checksum]
    B --> D[file<br>the file in the computer]
```

Only the first two rows are public. This is what each module has:

| Module | Purpose |
|---|---|
| `disk`, `files`, `recycle_bin`, `transfer`, `search`, `maintenance` | What is public: the disk, and one module for each group of operations |
| `session` | An open disk. All the groups share it. It has the lock, and is the only one that saves |
| `tree`, `metadata` | The entries in memory, and how they are written |
| `path`, `types`, `error`, `monitor`, `size` | The values that the operations receive and return |
| `storage` | The header, the superblocks, the allocation of clusters, the blobs with the contents of files, keys, encryption and compression |

`Node` and `Entry` are different things. A `Node` is private, and can change. An `Entry` is a description for who uses the library, and never changes,
even if the disk does. Nobody outside the library can reach the tree, so nobody can change it without the lock.

## How it works

### Opening a disk

The whole tree of names, dates and folders is read to memory, but not the contents of the files. Therefore listing and searching do not read the disk
file, and the memory in use depends on the number of files and not on their size.

### Changing a disk

Every change goes through `Session::change`, which saves it or undoes it. This is what happens in `disk.files().write("/notes.txt", content)`:

```mermaid
sequenceDiagram
    participant U as Caller
    participant F as Files
    participant S as Session
    participant B as Blobs
    participant D as Disk file
    U->>F: write
    F->>S: change
    activate S
    Note over S: Takes the lock
    S->>B: Write the contents
    B->>D: Blocks, in free clusters
    Note over S: Changes the tree<br>in memory
    S->>D: The metadata, in free clusters
    S->>D: Flush, superblock, flush
    Note over S: Releases the lock
    deactivate S
    S-->>U: Calls the subscribers
    S-->>U: Entry
```

If anything fails before the superblock, the session reads the previous state again from the disk file, where it is still intact. There is no code to
undo each operation.

### Transactions

Without a transaction, each change is saved on its own. Inside one, the changes stay in memory until `commit`, and dropping the transaction undoes them.
The contents of new files are written immediately, but nothing refers to them until the commit. Saving writes all the metadata, so a transaction is
also much faster for many small changes.

### Reading files

`Files::open` returns a `FileReader`, which decrypts one block at a time and can go directly to any position. If the file is deleted or replaced in the
meantime, the reader still gives the previous contents: the session does not reuse their clusters until it is dropped.

### Threads

One lock protects a disk, so it can be used from several threads.

- Reading from a `FileReader` does not hold the lock.
- Everything else does, including long operations such as importing, exporting and verifying. Others wait for them.
- A transaction belongs to the disk, and not to a thread. What other threads change while it is open is part of it too.
- Subscribers are called after saving, outside the lock, in the thread that made the change.

A file can be opened by one process to write, or by several to read.

## Errors

The library has one type, `fileboxer::Error`, with a variant for each situation. The command line shows its message, in English, and the application
chooses a text in the language of the user by its variant:

| Variant | Exit code of `fbox` | In the application |
|---|---|---|
| `InvalidOperation` | 1 | A message |
| `InvalidPath`, `InvalidArgument` | 2 | A message |
| `NotFound` | 3 | A message |
| `AlreadyExists`, `HostFileExists`, `ReadOnly` | 4 | Asks whether to continue, when adding, copying or deleting |
| `InUse` | 4 | A message |
| `InvalidPassword` | 5 | Asks again |
| `DiskFull` | 6 | A message |
| `Corrupted`, `InvalidFormat`, `UnsupportedVersion` | 7 | A message |
| A panic | 101 | A mistake in the code: offers to save a report, the next time that it starts |

Panics are only for mistakes in the code. What a disk contains must never cause one. All the exit codes are in [cli.md](cli.md).

## The command line

| Module | Purpose |
|---|---|
| `arguments` | The commands and their options, which clap reads |
| `commands` | What each command does |
| `context` | What all commands share: passwords, JSON, quiet mode, and opening the disk |
| `views` | The results as JSON and as text |

A command does not write directly. It gives its result to the `Context`, which writes JSON or text.

## The desktop application

It uses [GPUI](https://gpui.rs), which draws with the graphics card, and the controls of [GPUI Kit](https://gpui-kit.com). The models do not know the
views:

```mermaid
flowchart LR
    V[Views] -->|read and call| M[Models]
    M -->|notify| V
    M --> L[fileboxer]
    M --> I[Dialogs, SettingsStore<br>and FileAssociation]
    I -.-> R[Real windows,<br>files and system]
    I -.-> F[Fakes in tests]
```

| Module | Purpose |
|---|---|
| `application`, `disk` | `Application` has the open disks, and there is a `DiskModel` for each one |
| `search`, `selection`, `entries`, `copier` | Parts of a `DiskModel` |
| `dialogs` | The model of each dialog |
| `views` | What is drawn, and handling the mouse, the keyboard and dragging |
| `services`, `settings`, `log`, `operations` | Dialogs, settings, the clipboard, the log, and running long operations |
| `texts`, `errors`, `formatting` | The texts in each language, and how to show errors, dates and sizes |

- **Models do not know any control.** They ask for dialogs and file pickers through the `Dialogs` trait, so tests answer them without a window.
- **Long operations go through `Operations`.** It runs them outside the thread of the interface, one at a time for each disk, shows the progress, allows
  cancelling and explains the errors that are expected.
- **Texts are in `texts/*.json`.** `tr("Key")` gives the one of the current language.
- **`main.rs` puts everything together.**

## The tests

| Crate | How it tests |
|---|---|
| `fileboxer` | Real disks in a temporary folder, with a clock that the test controls. It also damages files on purpose, to check that it is noticed. The examples of the documentation are tests too |
| `fileboxer-cli` | Runs `fbox`, and checks the output and the exit code |
| `fileboxer-desktop` | `disks` and `application` use the models with fake dialogs. `interaction` uses a window without a screen, with the mouse and the keyboard. `screenshots` draws every view in every language |

The tests of the application also check that every text exists in every language, and that all are used.

## The install packages

Every package has both applications in one folder, that `packaging/build.sh` creates. The rest of `packaging` puts that folder in the format of each
system:

| Folder | Package | Tool | Builds on |
|---|---|---|---|
| `linux` | deb and rpm | nFPM | Linux |
| `flatpak` | Flatpak | flatpak-builder | Linux |
| `snap` | Snap | snapcraft, after `prepare.sh` | Linux |
| `windows` | MSI | WiX, whose licence the project accepts | Windows |
| `macos` | pkg | The tools of Xcode | macOS |
| `launchpad` | The source package that Launchpad builds | dpkg | Linux |

The applications for Linux are built in Debian 12, because they do not work where the C library is older than the one of the system that builds them.

`packaging/test.sh` checks a package that is installed. The Package workflow builds and tests all of them, and adds them to a release.
[publishing.md](publishing.md) explains how to make one.

The packages declare the association of `.fbox` files. They have a file called `installed-package`, which tells `fileboxer-shell` not to change it.

## How to add something

### A search filter

Implement `EntryFilter`, or use a function. The finder does not need to know it, so it can even be outside the library:

```rust
let photos = SearchQuery::new("*").filter(|entry: &Entry| entry.is_file() && entry.name().ends_with(".jpg"));
```

### A compression or encryption algorithm

1. Add a variant to `Compression` or `Encryption`. The number is written to disks, so it can never change.
2. Implement it in `storage/compression.rs` or `storage/security.rs`. The compiler shows what is missing.
3. Describe it in [disk-format.md](disk-format.md). The implementations in other languages also need it to open those disks.

### A command

Add it to `Command` in `arguments.rs`, and what it does to `commands.rs`. Describe it in [cli.md](cli.md).

### A dialog

1. Create its model in `dialogs`, and add it to the `Dialog` enum.
2. Create its view in `views/dialogs`, and show it in `WindowDialogs`.
3. Add it to `tests/screenshots.rs`.

### An operation on files

Add it to `Files`, and implement it inside `Session::change` if it changes the disk, or `Session::read` if it does not. Check everything that can fail
before changing the tree, and report the change so that the subscribers know about it.

## Decisions

| Decision | Why |
|---|---|
| The tree of entries is in memory, and is saved whole | Searching and listing never read the disk, and one small write is enough to go from one complete state to the next. The cost is that saving takes longer with more entries, so many changes should share a transaction |
| Copies of a file share its contents | Copying is immediate and takes almost no space |
| Compress, and then encrypt | Encrypted data cannot be compressed |
| A random key for each disk and for each file | Equal contents do not look equal, and changing the password does not encrypt everything again |
| Authenticated encryption: AES-256-GCM and ChaCha20-Poly1305 | It also detects changes |
| Copy on write | A crash cannot destroy the disk |
| Defragmenting writes a new disk file next to the current one, with the data still encrypted | Decrypted files never reach the temporary folder |
| Paths are compared by segment | `/foobar` is not inside `/foo` |
| Recycled entries have identifiers | Any name can be recycled, more than once |
| The library is synchronous | It does not force an asynchronous runtime on who uses it |
| Unsafe code is not allowed | The disks come from other people |
| Importing skips links to folders and reads links to files | Following links to folders may never end |
| Deleting read-only files needs a confirmation, or `--force` in the command line | Safety |
| Error reports are saved in a file, and the user decides what to do with them | Privacy |
| The desktop application draws its window again after its size changes | GPUI 0.3 can lose a frame in X11. See `MainView::draw_again` |
