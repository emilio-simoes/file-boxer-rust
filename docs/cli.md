# The command line

`fbox` creates virtual disks and works with what is inside them. `fbox --help` lists the commands, and `fbox <command> --help` explains each one.

- [Commands](#commands): [disks](#disks), [files and directories](#files-and-directories), [adding and extracting](#adding-and-extracting),
  [searching](#searching), [the recycle bin](#the-recycle-bin), [maintenance](#maintenance), [the desktop](#the-desktop)
- [Options of every command](#options-of-every-command)
- [Passwords](#passwords)
- [Results](#results)
- [Examples](#examples)

## Commands

| Command | What it does |
|---|---|
| [`create`](#create) | Creates a virtual disk |
| [`info`](#info) | Shows the properties of a disk |
| [`label`](#label) | Changes the label of a disk |
| [`resize`](#resize) | Changes the maximum size of a disk |
| [`password`](#password) | Changes the password of a disk |
| [`list`, `ls`](#list-ls) | Lists a directory |
| [`tree`](#tree) | Shows a directory as a tree |
| [`stat`](#stat) | Shows the properties of a file or directory |
| [`mkdir`](#mkdir) | Creates directories |
| [`remove`, `rm`](#remove-rm) | Deletes files and directories, or puts them in the recycle bin |
| [`move`, `mv`](#move-mv-and-copy-cp) | Moves files and directories |
| [`copy`, `cp`](#move-mv-and-copy-cp) | Copies files and directories |
| [`rename`](#rename) | Changes the name of a file or directory |
| [`attrib`](#attrib) | Hides files and directories, or makes them read-only |
| [`add`](#add) | Adds files of the computer to a disk |
| [`extract`](#extract) | Extracts files from a disk to the computer |
| [`cat`](#cat) | Writes a file to the standard output |
| [`put`](#put) | Creates a file from the standard input |
| [`find`](#find) | Searches for files and directories |
| [`recycle-bin`](#the-recycle-bin) | Lists, restores and deletes what is in the recycle bin |
| [`verify`](#verify) | Checks that no file is damaged |
| [`defrag`](#defrag) | Removes unused space |
| [`format`](#format) | Deletes everything in a disk |
| [`backup`](#backup) | Saves a compressed copy of a disk |
| [`restore`](#restore) | Recreates a disk from a backup |
| [`associate`](#associate-and-dissociate) | Opens disks with the desktop application |
| [`dissociate`](#associate-and-dissociate) | Undoes `associate` |

In this document, `<value>` is required, `[value]` is optional, and `...` means one or more.

- **Paths inside a disk** use `/` and start at the root, so `/Reports` and `Reports` are the same. Upper and lower case are different.
- **Sizes** can have a unit: `4096`, `500KB`, `1.5GB`. Each unit is 1024 times the previous one.
- **Dates** are `year-month-day`, such as `2026-12-31`, in the time zone of the computer.
- **Commands with several paths** do everything or nothing: if one fails, the disk stays as it was.

### Disks

#### create

```
fbox create <disk> [options]
```

| Option | Meaning | Default |
|---|---|---|
| `-l`, `--label <label>` | The label | The name of the file |
| `--owner <owner>` | The owner, also of the files added later | The current user |
| `-e`, `--encryption <type>` | `None`, `Aes256Gcm` or `ChaCha20Poly1305`. It needs a password | `None` |
| `-c`, `--compression <type>` | `None`, `Zstandard` or `Brotli` | `None` |
| `--max-size <size>` | The maximum size of the disk file, at least 64 KB. It grows as files are added | 2 GB |
| `--cluster-size <size>` | `ExtraSmall` (512 bytes), `Small` (1 KB), `Medium` (2 KB), `Default` (4 KB), `Large` (8 KB), `ExtraLarge` (16 KB) or `Fat32` (32 KB) | `Default` |
| `-f`, `--force` | Replaces the file if it exists | |

The encryption, the compression and the size of the clusters cannot be changed later.

```sh
fbox create private.fbox --label Private --encryption Aes256Gcm --compression Zstandard
```

#### info

```
fbox info <disk> [--header]
```

Shows the label, the owner, the algorithms, the space and the fragmentation. `--header` shows only what is available without the password.

```console
$ fbox info private.fbox --header
Id:           15eed9cf-28f2-4002-b3e1-9fd631b6626d
Created:      2026-12-30 12:45
Cluster size: 4 KB
Compression:  Zstandard
Encryption:   Aes256Gcm
```

#### label

```
fbox label <disk> <label>
```

```sh
fbox label private.fbox "Old files"
```

#### resize

```
fbox resize <disk> <size>
```

Changes the maximum size. This is only a limit: files are never deleted, and the disk file does not change its size.

It cannot be less than 64 KB, or than the space in use, which includes the recycle bin:

```console
$ fbox resize private.fbox 500KB
fbox: The disk is using 988 KB (1011712 bytes), so its maximum size cannot be 500 KB.
```

To make a disk smaller, free some space first, and use [`defrag`](#defrag) at the end. Deleting files can leave unused space in the middle of the disk
file. Without `defrag`, the file can stay larger than the new maximum, and adding files can fail as if the disk was full.

```sh
fbox recycle-bin empty private.fbox
fbox resize private.fbox 200MB
fbox defrag private.fbox
```

#### password

```
fbox password <disk> [--new-password-file <file>]
```

Changes the password of an encrypted disk. The current password is given as in any other command, and the new one is the first line of the file. Without
the option, it is asked for in the terminal. Older copies and backups still open with the previous password.

```sh
fbox password private.fbox --new-password-file new.txt
```

### Files and directories

#### list, ls

```
fbox list <disk> [path] [options]
```

| Option | Meaning |
|---|---|
| `-l`, `--long` | Shows attributes, sizes and dates |
| `-r`, `--recursive` | Lists the subdirectories too, with full paths |
| `-a`, `--all` | Includes hidden entries |

The default path is the root. In the first column, `d` is a directory, `r` is read-only and `h` is hidden.

```console
$ fbox ls private.fbox /Documents -l -r
d--              2026-12-30 12:45  /Documents/Photos/
---   292.97 KB  2026-12-30 12:45  /Documents/Photos/beach.jpg
---      1000 B  2026-12-30 12:45  /Documents/Photos/snow.png
---         7 B  2026-12-30 12:45  /Documents/report.pdf
```

#### tree

```
fbox tree <disk> [path] [-a|--all]
```

```console
$ fbox tree private.fbox /Documents
/Documents
├── Photos/
│   ├── beach.jpg
│   └── snow.png
└── report.pdf
```

#### stat

```
fbox stat <disk> <path>
```

Shows the size, the space on disk, the owner, the attributes and the dates. For a directory, it adds up everything inside.

```console
$ fbox stat private.fbox /Documents
Path:         /Documents
Type:         Directory
Size:         293.95 KB (301007 bytes)
Size on disk: 304 KB (311296 bytes)
Contents:     3 files, 1 directories
Owner:        ana
Attributes:   None
Created:      2026-12-30 12:45
Modified:     2026-12-30 12:45
Accessed:     2026-12-30 12:45
```

#### mkdir

```
fbox mkdir <disk> <path>...
```

Creates the missing parents too. It is not an error if the directory already exists.

```sh
fbox mkdir private.fbox /Reports/2026 /Photos
```

#### remove, rm

```
fbox remove <disk> <path>... [options]
```

| Option | Meaning |
|---|---|
| `-r`, `--recursive` | Deletes directories that are not empty |
| `-f`, `--force` | Deletes read-only entries too |
| `--recycle` | Puts them in the recycle bin. Directories do not need `--recursive` |

Without `--recycle`, they cannot be recovered.

```sh
fbox rm private.fbox /Reports/2025 --recycle
```

#### move, mv and copy, cp

```
fbox move <disk> <source>... <destination> [--overwrite]
fbox copy <disk> <source>... <destination> [--overwrite]
```

If the destination is a directory that exists, the sources go inside it. If not, it is the new path, and there can only be one source. `--overwrite`
replaces files and merges directories. Copies share the contents with the original, so they take almost no space.

```sh
fbox mv private.fbox /draft.pdf /Reports/final.pdf     # moves and renames
fbox cp private.fbox /a.txt /b.txt /Reports            # copies both into the directory
```

#### rename

```
fbox rename <disk> <path> <name>
```

The name is only the new name, and not a path.

```sh
fbox rename private.fbox /Reports/final.pdf summary.pdf
```

#### attrib

```
fbox attrib <disk> <path>... [--hidden <true|false>] [--read-only <true|false>]
```

At least one of the options is necessary, and what is not mentioned does not change.

```sh
fbox attrib private.fbox /Reports/summary.pdf --read-only true --hidden false
```

### Adding and extracting

#### add

```
fbox add <disk> <source>... [options]
```

| Option | Meaning | Default |
|---|---|---|
| `-t`, `--to <directory>` | The directory of the disk that receives them. It is created if necessary | The root |
| `--overwrite` | Replaces files that exist | |

Directories are added with everything inside. Links to files are read, and links to directories inside them are skipped.

```sh
fbox add private.fbox ~/Documents report.pdf --to /Backup
```

#### extract

```
fbox extract <disk> [path...] [options]
```

| Option | Meaning | Default |
|---|---|---|
| `-o`, `--output <directory>` | The directory of the computer that receives them. It is created if necessary | The current one |
| `--overwrite` | Replaces files that exist | |

Without paths, it extracts everything.

```sh
fbox extract private.fbox /Backup/report.pdf --output ~/Desktop
```

#### cat

```
fbox cat <disk> <path>
```

Writes the bytes of a file, without changing them, to the standard output.

```sh
fbox cat private.fbox /notes.txt | less
```

#### put

```
fbox put <disk> <path> [--overwrite]
```

Creates a file with the standard input. It cannot be used with `--password-stdin`.

```sh
date | fbox put private.fbox /last-run.txt --overwrite
```

### Searching

#### find

```
fbox find <disk> [pattern] [options]
```

| Option | Meaning | Default |
|---|---|---|
| `-m`, `--match <type>` | How to read the pattern: `Wildcard`, `Contains`, `Exact` or `Regex` | `Wildcard` |
| `-i`, `--in <directory>` | Where to search | The root |
| `-t`, `--type <type>` | Only `File` or `Directory` | Both |
| `--no-recursion` | Does not search the subdirectories | |
| `--case-sensitive` | Upper and lower case are different | They are the same |
| `-a`, `--all` | Includes hidden entries, and what is inside hidden directories | |
| `--read-only` | Only read-only entries | |
| `--min-size <size>`, `--max-size <size>` | Only files with these sizes | |
| `--created-since <date>`, `--created-until <date>` | Created between these days, both included | |
| `--modified-since <date>`, `--modified-until <date>` | Modified between these days, both included | |
| `--limit <number>` | Stops after this number of results | |
| `-l`, `--long` | Shows attributes, sizes and dates | |

An entry must meet all the conditions. Without a pattern, all names match.

| Match | Pattern | Finds |
|---|---|---|
| `Wildcard` | `"*.jpg;*.png"` | Names with one of the endings. `*` is any text, `?` is any character, and `;` separates patterns |
| `Wildcard` | `"Documents/**/*.jpg"` | With `/`, the path is compared from the directory of the search. `**` is any number of directories |
| `Contains` | `report` | Names with this text |
| `Exact` | `report.pdf` | Only this name |
| `Regex` | `'^s.*\.png$'` | Names that match a [regular expression](https://docs.rs/fancy-regex/latest/fancy_regex/#syntax), which can be just a part of the name |

Write patterns between quotes, or the shell may replace them with the files of the current directory.

```sh
fbox find private.fbox "*.jpg;*.png" --in /Documents --min-size 1MB --long
fbox find private.fbox --type file --modified-since 2026-01-01
```

It is not an error to find nothing: the exit code is also 0.

### The recycle bin

```
fbox recycle-bin list <disk>
fbox recycle-bin restore <disk> <id>... [-t|--to <path>]
fbox recycle-bin delete <disk> <id>...
fbox recycle-bin empty <disk>
```

| Command | What it does |
|---|---|
| `list` | Shows the identifier, the date, the size and the original path of each entry |
| `restore` | Puts entries back in their original paths. With `--to`, one entry goes to another path, that includes its name |
| `delete` | Deletes entries permanently |
| `empty` | Deletes everything in the recycle bin permanently |

Entries get there with `remove --recycle`, and take space until they are deleted.

```console
$ fbox recycle-bin list private.fbox
d435c543-c62b-4c2e-9fd8-884f18fd96a6  2026-12-30 12:45   293.95 KB  /Documents/Photos
$ fbox recycle-bin restore private.fbox d435c543-c62b-4c2e-9fd8-884f18fd96a6 --to /Photos
Restored /Photos.
```

### Maintenance

#### verify

```
fbox verify <disk>
```

Reads all the files, including those in the recycle bin. If any is damaged, it shows their paths and the exit code is 7.

```console
$ fbox verify private.fbox
Checked 3 files. Damaged: 0.
```

#### defrag

```
fbox defrag <disk>
```

Stores each file in one piece and removes the unused space. It writes a new file next to the disk, so there must be space for both.

#### format

```
fbox format <disk> --force
```

Deletes all the files and the recycle bin permanently. The label, the password and the other properties stay. Without `-f` or `--force`, it does nothing
and ends with an error.

#### backup

```
fbox backup <disk> <backup> [--overwrite]
```

Saves a compressed copy, usually with the extension `.fbak`. It does not need the password, and an encrypted disk stays encrypted in the backup.

#### restore

```
fbox restore <backup> <disk> [--overwrite]
```

Creates a disk from a backup, and checks that the backup is not damaged. The disk has the password that it had at the time of the backup.

```sh
fbox backup private.fbox private.fbak
fbox restore private.fbak recovered.fbox
```

### The desktop

#### associate and dissociate

```
fbox associate <application>
fbox dissociate
```

Makes the system open `.fbox` files with the desktop application, or stop doing it. It only affects the current user, and works on Linux and Windows.

The [install packages](install.md) make the association themselves, so these commands do not work in them.

```sh
fbox associate ~/apps/fileboxer
```

## Options of every command

| Option | Meaning |
|---|---|
| `-p`, `--password <password>`, `--password-file <file>`, `--password-stdin` | The password. See [Passwords](#passwords) |
| `--json` | Shows the results as JSON. See [Results](#results) |
| `-q`, `--quiet` | Hides messages |
| `-h`, `--help` | Explains the command |

`fbox --version` shows the version.

## Passwords

From the most to the least recommended:

| How | Notes |
|---|---|
| `FILEBOXER_PASSWORD` | Used when no option is given |
| `--password-file <file>` | The first line of the file |
| `--password-stdin` | The first line of the standard input |
| `--password <password>` | Other users can see it in the list of processes |

In a terminal, `fbox` asks for the password when it is needed and none was given.

## Results

`--json` writes the results as JSON in the standard output. Errors and progress always go to the standard error. `--quiet` hides messages, but
not what was asked for.

```console
$ fbox find private.fbox "*.pdf" --json
[
  {
    "path": "/Documents/report.pdf",
    "name": "report.pdf",
    "type": "file",
    "length": 7,
    "sizeOnDisk": 4096,
    "isHidden": false,
    "isReadOnly": false,
    "owner": "ana",
    "createdOn": "2026-12-30T12:45:46.3115432+00:00",
    "modifiedOn": "2026-12-30T12:45:46.3115432+00:00",
    "accessedOn": "2026-12-30T12:45:48.7370164+00:00"
  }
]
```

| Exit code | Meaning |
|---|---|
| 0 | It worked |
| 1 | Another error |
| 2 | Wrong use of the command |
| 3 | The file, directory or disk does not exist |
| 4 | It already exists, is read-only or is in use |
| 5 | The password is missing or wrong |
| 6 | The disk is full |
| 7 | The file is damaged or is not a virtual disk |
| 130 | Cancelled with Ctrl+C |

## Examples

```sh
# A backup every night, which does not need the password
fbox backup private.fbox "/backups/private-$(date +%F).fbak"

# Add only if the disk is healthy
fbox verify private.fbox && fbox add private.fbox report.pdf --to /Reports

# From and to other programs
pg_dump shop | fbox put private.fbox /dumps/shop.sql
fbox cat private.fbox /dumps/shop.sql | grep "CREATE TABLE"
```
