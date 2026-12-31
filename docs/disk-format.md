# Format of a virtual disk

Version 1. Extension `.fbox`. This is enough to write another implementation, in any language.

- [Overview](#overview)
- [Conventions](#conventions)
- [Header](#header)
- [Superblocks](#superblocks)
- [Clusters](#clusters)
- [Blobs](#blobs)
- [Keys](#keys)
- [Metadata](#metadata)
- [Opening a disk](#opening-a-disk)
- [Changing a disk](#changing-a-disk)
- [Backups](#backups)
- [Example: a disk without encryption](#example-a-disk-without-encryption)
- [Example: the keys of an encrypted disk](#example-the-keys-of-an-encrypted-disk)

## Overview

A virtual disk is one file that contains a complete file system. It has a small area with a fixed size at the start, and everything else is in
*clusters*, which are pieces of equal size:

```
0        64           1024           1280    2048           2304    4096
┌────────┬────────────┬──────────────┬───────┬──────────────┬───────┬───────────┬───────────┬──
│ header │ (reserved) │ superblock 0 │  ...  │ superblock 1 │  ...  │ cluster 0 │ cluster 1 │ ...
└────────┴────────────┴──────────────┴───────┴──────────────┴───────┴───────────┴───────────┴──
```

| Part | What it is |
|---|---|
| Header | Identifies the file as a virtual disk, and says which algorithms it uses. It never changes |
| Superblock | Says where the metadata is. There are two, and only one of them is current |
| Metadata | The names, dates and folders, and where the contents of each file are |
| Blob | A sequence of bytes stored in clusters: the contents of a file, or the metadata |
| Block | A piece of a blob, of up to 128 KiB. Each one is compressed, encrypted and verified alone |

Each part leads to the next one:

```mermaid
flowchart LR
    H[Header] -->|algorithms and<br>size of a cluster| S
    S[Current<br>superblock] -->|position| M[Metadata]
    M -->|ranges of clusters| A[Blob of<br>photo.jpg]
    M -->|ranges of clusters| B[Blob of<br>notes.txt]
    A --> A0[Block 0] & A1[Block 1] & A2[Block 2]
    B --> B0[Block 0]
```

Three ideas explain most of the format:

1. **Nothing in use is overwritten.** Changes go to free clusters, and writing a superblock makes all of them valid at once.
2. **Everything is verified.** Each part has a checksum or an authentication tag, so damage is noticed when it is read.
3. **The metadata is stored like any file.** It is compressed and encrypted in the same way, so the names of files are secret too.

## Conventions

| Where | Order of the bytes in numbers |
|---|---|
| Header, superblocks, blocks and nonces | Big-endian: the most significant byte first |
| Metadata and backups | Little-endian: the least significant byte first |

Offsets and sizes are in bytes. Reserved bytes are written as zeros.

### Checksums

Checksums are CRC-32C (Castagnoli) **without the usual final inversion**: they start at `FFFFFFFF`, and the result is stored as it is, in
big-endian. With a library that calculates the usual CRC-32C, invert all the bits of its result.

| Data | Usual CRC-32C | Stored in a disk |
|---|---|---|
| `123456789` in ASCII | `E3069283` | `1CF96D7C` |

```python
def checksum(data):
    crc = 0xFFFFFFFF
    for byte in data:
        crc ^= byte
        for _ in range(8):
            crc = (crc >> 1) ^ (0x82F63B78 if crc & 1 else 0)
    return crc  # The usual CRC-32C would return crc ^ 0xFFFFFFFF.
```

## Header

The first 64 bytes. It is written when the disk is created, and never changes.

| Offset | Size | Contents |
|---|---|---|
| 0 | 2 | `42 CD` |
| 2 | 2 | Version: 1 |
| 4 | 16 | `File Boxer File` in ASCII, and a zero |
| 20 | 8 | Creation date, in milliseconds since 1970 (UTC) |
| 28 | 16 | Identifier of the disk: a random UUID, in the usual order of RFC 9562 |
| 44 | 4 | Size of a cluster: 512, 1024, 2048, 4096, 8192, 16384 or 32768 |
| 48 | 1 | Encryption: 0 none, 1 AES-256-GCM, 2 ChaCha20-Poly1305 |
| 49 | 1 | Compression: 0 none, 1 Zstandard, 2 Brotli |
| 50 | 10 | Zeros |
| 60 | 4 | Checksum of the previous 60 bytes |

When there is encryption, the 64 bytes are authenticated together with the master key (see [Keys](#keys)). If somebody changes the algorithms, or
anything else in the header, the disk no longer opens.

The header is never encrypted. Without the password, it is possible to see the creation date, the identifier, the algorithms, and about how much
space is used. The label, the owner, the names and the contents are secret.

## Superblocks

A superblock says where the current metadata is. There are two places for them, at the offsets 1024 and 2048, and each one has 256 bytes.

| Offset | Size | Contents |
|---|---|---|
| 0 | 8 | Sequence |
| 8 | 8 | First cluster of the metadata |
| 16 | 8 | Number of clusters of the metadata |
| 24 | 8 | Original length of the metadata |
| 32 | 8 | Stored length of the metadata |
| 40 | 32 | Salt of the metadata |
| 72 | 4 | Iterations to derive the key, or 0 without encryption |
| 76 | 32 | Salt of the password |
| 108 | 12 | Nonce of the master key |
| 120 | 32 | Encrypted master key |
| 152 | 16 | Tag of the master key |
| 168 | 84 | Zeros |
| 252 | 4 | Checksum of the previous 252 bytes |

Without encryption, everything from 72 to 251 is zero.

The *sequence* grows by one with each change, and its first value is 1. Even sequences go to the offset 1024 and odd ones to the offset 2048, so
writing a superblock never touches the previous one:

| Change | Sequence | At 1024 | At 2048 | Current |
|---|---|---|---|---|
| The disk is created | 1 | empty | **1** | 1 |
| A file is added | 2 | **2** | 1 | 2 |
| The file is renamed | 3 | 2 | **3** | 3 |
| The computer stops while writing the next one | 4 | damaged | 3 | 3 |

The current superblock is the one with the highest sequence, among those with a valid checksum. An empty place, with only zeros, does not have a
valid checksum. If none is valid, the disk is damaged.

## Clusters

The space after the first 4096 bytes is divided into clusters, numbered from 0:

```
offset of a cluster = 4096 + number × size of a cluster
```

With clusters of 4096 bytes, cluster 0 is at 4096 and cluster 10 is at 45056.

A *range* is a first cluster and a number of clusters that follow each other. A blob uses one or more ranges, in order, and its bytes continue from
the end of one range to the start of the next one. What is left of its last cluster is filled with zeros:

```
blob with the ranges (2, 2) and (6, 1)

cluster     0        1        2        3        4        5        6
        ┌────────┬────────┬────────┬────────┬────────┬────────┬────────┐
        │        │        │ part 1 │ part 2 │        │        │ part 3 │
        └────────┴────────┴────────┴────────┴────────┴────────┴────────┘
```

Two blobs never share a cluster, and neither do a blob and the current metadata. A cluster that is in no range is free. There is no table of free
space, so there is none that could be wrong.

The size of the clusters is a choice between space and fragmentation. Small files take at least one cluster, so large clusters waste more. This is
the space that a file of 1000 bytes takes, which is 1008 with the header and the tag of its block, without encryption or compression:

```mermaid
xychart-beta
    title "Space taken by a file of 1000 bytes"
    x-axis "Size of a cluster" ["512", "1 K", "2 K", "4 K", "8 K", "16 K", "32 K"]
    y-axis "Bytes" 0 --> 35000
    bar [1024, 1024, 2048, 4096, 8192, 16384, 32768]
```

## Blobs

A blob is the contents of a file, or the metadata. Blobs never change after they are written: a new version of a file is a new blob. Empty files have
no blob.

The contents are divided into blocks of 128 KiB (131,072 bytes), and only the last one can be smaller. Because the blocks are independent, it is
possible to read the middle of a large file without decrypting all of it.

```
contents    │      128 KiB      │      128 KiB      │  44 KiB │      a file of 300 KiB

stored      │H│ payload 0 │T│H│ payload 1 │T│H│payload 2│T│000│      H: header, T: tag
```

Stored blocks follow each other without any alignment. This is each one of them:

| Size | Contents |
|---|---|
| 4 | The header of the block |
| variable | The payload |
| 16 or 4 | The tag: 16 bytes with encryption, or 4 without it |

### The header of a block

It is a number of 32 bits:

```
 31           30           29                                0
┌────────────┬────────────┬───────────────────────────────────┐
│ compressed │ last block │ length of the payload             │
└────────────┴────────────┴───────────────────────────────────┘
```

The length does not include the header or the tag, and goes from 1 to 131,072. Some examples:

| Header | Compressed | Last block | Length of the payload |
|---|---|---|---|
| `40 00 00 11` | no | yes | 17 |
| `80 00 01 3B` | yes | no | 315 |
| `C0 00 01 04` | yes | yes | 260 |
| `00 02 00 00` | no | no | 131,072 |

To find a block, read the headers of all the previous ones: the next block starts 4 + the length of the payload + the size of the tag later.

### Writing a block

```mermaid
flowchart LR
    A[Up to 128 KiB<br>of contents] --> B{Does compressing<br>make it smaller?}
    B -->|yes| C[Compressed]
    B -->|no| D[As it is]
    C --> E{Is the disk<br>encrypted?}
    D --> E
    E -->|yes| F[Encrypt<br>Tag of 16 bytes]
    E -->|no| G[Leave as it is<br>Checksum of 4 bytes]
    F --> H[Header + payload + tag]
    G --> H
```

- **Compression** comes first, because encrypted data cannot be compressed. The result is a complete Zstandard frame or Brotli stream, that does not
  depend on the other blocks. The level is a choice of who writes. A block that does not get smaller is stored without compression, so a disk with
  compression can have both kinds of blocks.
- **With encryption**, each blob has its own key (see [Keys](#keys)). The nonce has 12 bytes: 4 zeros, and the index of the block in 8 bytes. The
  associated data is the header of the block.
- **Without encryption**, the tag is the checksum of these bytes together: the index of the block in 8 bytes, the header of the block, and the
  payload.

The index of the first block is 0. For example, the nonce of the third block is `00 00 00 00 00 00 00 00 00 00 00 02`.

The tag covers the index, which is not stored, and the header, which has the mark of the last block. This is how problems are noticed:

| Problem | Why it is noticed |
|---|---|
| Changed | The tag is wrong |
| Moved or repeated | The index is not the one that made the tag |
| Missing at the end | The new last block does not have the mark |
| From another blob | With encryption, the key is different |

Without encryption, this protects against accidents, but not against people: anybody can calculate a checksum.

## Keys

This only applies to disks with encryption. The password does not encrypt the contents. It encrypts a random *master key*, and the keys of the blobs
come from that one:

```mermaid
flowchart TD
    P[Password] --> K["PBKDF2-HMAC-SHA512<br>salt and iterations of the superblock"]
    K --> D[Key from the password]
    D --> U["AES-256-GCM<br>nonce and tag of the superblock<br>associated data: the header"]
    W[Encrypted master key<br>of the superblock] --> U
    U --> M[Master key]
    M --> B1["HKDF-SHA256<br>salt of the metadata"] --> C1[Key of the metadata]
    M --> B2["HKDF-SHA256<br>salt of a blob"] --> C2[Key of that blob]
```

1. Normalise the password to Unicode form C, and encode it as UTF-8. Without this, `é` could be two different passwords, because some systems write it
   as one character and others as two.
2. PBKDF2-HMAC-SHA512, with the salt and the iterations of the superblock, gives a key of 32 bytes. New disks use 600,000 iterations.
3. That key decrypts the master key, always with AES-256-GCM, even if the contents use ChaCha20-Poly1305. The associated data is the 64 bytes of the
   header. If the tag is wrong, so is the password, or the header was changed.
4. HKDF-SHA256 of the master key gives the key of each blob, of 32 bytes. The salt is the one of the blob, and the information is
   `FileBoxer blob v1` in ASCII.

| Value | Size | Changes |
|---|---|---|
| Master key | 32 | Never |
| Salt of the password, and nonce of the master key | 32 and 12 | Random each time the password changes |
| Salt of a blob | 32 | Random for each blob |

The random salts are essential. The nonces only count blocks, so two blobs with the same key would use the same nonces, which breaks both algorithms.
**Never use the same salt for different contents.**

Changing the password encrypts the same master key again, and does not touch the contents. Both superblocks must be replaced, or the previous password
would still work with the older one.

When reading, refuse more than 20,000,000 iterations. Otherwise, a malicious disk could take hours to open.

The format does not notice that the whole file was replaced with an older copy of itself: that copy is also valid.

## Metadata

The metadata is a blob, but it is always in a single range, which is in the superblock together with its salt and lengths. It has everything about the
disk that can change.

Decrypted and decompressed, it uses these types. Numbers are little-endian.

| Type | How it is stored | Example |
|---|---|---|
| count | An integer in groups of 7 bits, with the lowest first. The highest bit of each byte says that there are more (LEB128) | 17 is `11`, 300 is `AC 02` and 300,000 is `E0 A7 12` |
| text | A count of bytes, and the text in UTF-8 | `Demo` is `04 44 65 6D 6F` |
| date | 8 bytes: ticks of 100 ns since the year 1 (UTC) | 2026-01-02 03:04:05 is `80 00 B7 96 AB 49 DE 08` |

To convert a date: `ticks = 621,355,968,000,000,000 + milliseconds since 1970 × 10,000`.

This is its structure. `x*` is the element repeated as many times as the count before it says.

```
metadata   = version (1 byte: 1)
             label (text)
             owner (text)
             maximum length of the disk file (8 bytes)
             application data (count, bytes)
             blobs (count, blob*)
             root (entry)
             recycled (count, item*)

blob       = salt (32 bytes)
             length (count)
             stored length (count)
             has compressed blocks (1 byte: 0 or 1)
             ranges (count, range*)

range      = first cluster (count)
             clusters (count)

entry      = kind (1 byte: 0 file, 1 directory)
             name (text)
             attributes (1 byte: 1 read-only, 2 hidden, 3 both)
             owner (text)
             created (date)
             modified (date)
             accessed (date)
             if it is a directory: entries (count, entry*)
             if it is a file: number of its blob (count): from 1, or 0 if it is empty

item       = identifier (16 bytes)
             original path (text)
             date when it was recycled (date)
             entry
```

- The **length** of a blob is the one of the original contents. The **stored length** includes the headers and the tags of the blocks, but not the
  zeros at the end of the last cluster.
- **Application data** is for the programs that use the library. It has up to 4096 bytes.
- The **maximum length** limits the contents of files. The metadata ignores it, so that a full disk can still be cleaned.
- The **identifier of an item** is a random UUID, in the usual order of RFC 9562, like the one of the header. For example,
  `34b452b3-4210-49da-9a66-9e7b568c0504` is stored as `34 B4 52 B3 42 10 49 DA 9A 66 9E 7B 56 8C 05 04`.

### Files that share a blob

Files refer to blobs by their number, so copying a file only adds an entry:

```mermaid
flowchart LR
    R["/"] --> A[hello.txt] --> B1[Blob 1]
    R --> C[copy.txt] --> B1
    R --> E["empty.txt (blob 0)"]
    T[Recycled] --> G[gone.txt] --> B2[Blob 2]
```

The clusters of a blob are free when no entry uses it, including the recycled ones.

### Rules for the entries

Readers must check them, because names become the names of files in the computer when they are exported.

- The root is a directory with an empty name. Paths have up to 256 levels.
- Names are in Unicode form C, have from 1 to 255 bytes in UTF-8, and do not start or end with spaces.
- Names cannot be `.` or `..`, or contain `/`, `\` or control characters.
- Two entries of a directory cannot have the same name. `a` and `A` are different names.
- The number of a blob cannot be higher than the number of blobs.

## Opening a disk

```mermaid
flowchart TD
    A[Read the header] --> B{Are the first bytes, the version<br>and the checksum right?}
    B -->|no| X[Not a disk, unsupported or damaged]
    B -->|yes| C[Read both superblocks]
    C --> D{Is any checksum valid?}
    D -->|no| Y[Damaged]
    D -->|yes| E[Choose the highest sequence]
    E --> F{Is it encrypted?}
    F -->|yes| G[Decrypt the master key<br>with the password]
    F -->|no| H
    G --> H[Read the blob of the metadata]
    H --> I[Check the entries and the ranges]
    I --> J[Clusters in no range are free]
```

At the end, check that no two ranges overlap, including the one of the metadata, and that the file is long enough for all of them.

## Changing a disk

1. Write the new blobs and the new metadata in free clusters.
2. Flush, which means waiting until the system confirms that everything is stored.
3. Write the superblock that is not the current one, with the next sequence.
4. Flush.
5. The clusters that only the previous state used are now free. If they are at the end of the file, it can be made shorter.

```mermaid
sequenceDiagram
    participant W as Writer
    participant C as Clusters
    participant S as Superblocks
    Note over C,S: The current sequence is 7
    W->>C: New blobs, in free clusters
    W->>C: New metadata, in free clusters
    W->>C: Flush
    Note over C,S: If it stops before here,<br>the disk is still in state 7
    W->>S: Superblock with the sequence 8
    W->>S: Flush
    Note over C,S: The disk is in state 8
    Note over W,C: Only now can the clusters<br>of state 7 be used again
```

If anything stops before step 3 ends, the new superblock does not have a valid checksum, and the other one still points to a complete state. Without
the flush of step 2, the superblock could be stored before what it points to.

This is what happens to the clusters when a file is replaced:

```
                cluster   0      1      2      3      4
before                  │ file │ meta │      │      │          the superblock points to 1
writing                 │ file │ meta │ FILE │ META │          the superblock still points to 1
after step 4            │ free │ free │ FILE │ META │          the superblock points to 3
```

## Backups

Extension `.fbak`. It is a copy of the whole disk file, compressed. Making one does not need the password, and an encrypted disk stays encrypted in its
backup.

| Offset | Size | Contents |
|---|---|---|
| 0 | 8 | `FBOXBKUP` in ASCII |
| 8 | 1 | Version: 1 |
| 9 | 8 | Length of the disk file, little-endian |
| 17 | variable | Compressed with Zstandard: the disk file, followed by the 32 bytes of its SHA-256 |

To restore it, decompress as many bytes as the length says, and compare their SHA-256 with the 32 bytes that follow.

## Example: a disk without encryption

This disk has the label `Demo`, the owner `ana`, clusters of 512 bytes, and no encryption or compression. After it was created, the file `/hello.txt`
was added, with the text `Hello, FileBoxer!`. It has 5632 bytes: the first 4096, and 3 clusters.

```
offset   0      1024          2048          4096        4608        5120        5632
         │header│superblock 0 │superblock 1 │ cluster 0 │ cluster 1 │ cluster 2 │
                 sequence 2    sequence 1    old         hello.txt   metadata
                 current                     metadata
```

Creating the disk was the change 1, and wrote its metadata in cluster 0. Adding the file was the change 2: it wrote the contents in cluster 1, and new
metadata in cluster 2. Cluster 0 is now free, but its old bytes are still there.

### The header

```
0000  42 cd 00 01 46 69 6c 65 20 42 6f 78 65 72 20 46  B...File Boxer F
0010  69 6c 65 00 00 00 01 9b 7c a9 8c 88 b7 84 53 13  ile.....|.....S.
0020  4b 87 4d b4 b0 93 0a e8 de 1f 1a 08 00 00 02 00  K.M.............
0030  00 00 00 00 00 00 00 00 00 00 00 00 86 5a bb 85  .............Z..
```

| Bytes | Meaning |
|---|---|
| `42 cd` | A virtual disk |
| `00 01` | Version 1 |
| `46 69 ... 65 00` | `File Boxer File` and a zero |
| `00 00 01 9b 7c a9 8c 88` | 1,767,323,045,000 milliseconds: 2026-01-02 03:04:05 |
| `b7 84 ... 1a 08` | The identifier `b7845313-4b87-4db4-b093-0ae8de1f1a08` |
| `00 00 02 00` | Clusters of 512 bytes |
| `00` `00` | No encryption and no compression |
| `00` × 10 | Zeros |
| `86 5a bb 85` | Checksum |

### The current superblock

Both are valid, and the one at 1024 (`0400`) has the highest sequence:

```
0400  00 00 00 00 00 00 00 02 00 00 00 00 00 00 00 02  ................
0410  00 00 00 00 00 00 00 01 00 00 00 00 00 00 00 84  ................
0420  00 00 00 00 00 00 00 8c 86 2c 69 42 ce 68 9c b1  .........,iB.h..
0430  21 f7 ca 52 b1 0b ee 53 85 c5 fa a5 85 e9 59 a5  !..R...S......Y.
0440  d8 6a 38 aa ec 05 2c b6 00 00 00 00 00 00 00 00  .j8...,.........
  *   zeros
04f0  00 00 00 00 00 00 00 00 00 00 00 00 e0 d0 c9 66  ...............f
```

The sequence is 2, and the metadata starts in cluster 2 and takes 1 cluster. It has 132 bytes (`84`), stored in 140 (`8c`): the difference is the header
and the tag of its only block. The salt follows, and there are no iterations, because there is no encryption.

### The contents of the file

Cluster 1 is at 4096 + 1 × 512 = 4608 (`1200`):

```
1200  40 00 00 11 48 65 6c 6c 6f 2c 20 46 69 6c 65 42  @...Hello, FileB
1210  6f 78 65 72 21 96 a5 62 19 00 00 00 00 00 00 00  oxer!..b........
```

| Bytes | Meaning |
|---|---|
| `40 00 00 11` | The last block, not compressed, with a payload of 17 bytes |
| `48 65 ... 72 21` | `Hello, FileBoxer!` |
| `96 a5 62 19` | Checksum of `00 00 00 00 00 00 00 00` (the index), `40 00 00 11` and the payload |
| `00` ... | Zeros until the end of the cluster |

### The metadata

Cluster 2 is at 5120 (`1400`):

```
1400  40 00 00 84 01 04 44 65 6d 6f 03 61 6e 61 00 00  @.....Demo.ana..
1410  00 80 00 00 00 00 00 01 0e 2c cf 1c e5 35 a1 cc  .........,...5..
1420  b7 44 a1 c7 ef 36 d1 9f 12 63 c8 94 07 c3 63 ae  .D...6...c....c.
1430  86 45 00 a9 1f ff 55 a2 11 19 00 01 01 01 01 00  .E....U.........
1440  00 03 61 6e 61 80 00 b7 96 ab 49 de 08 80 00 b7  ..ana.....I.....
1450  96 ab 49 de 08 80 00 b7 96 ab 49 de 08 01 00 09  ..I.......I.....
1460  68 65 6c 6c 6f 2e 74 78 74 00 03 61 6e 61 80 00  hello.txt..ana..
1470  b7 96 ab 49 de 08 80 00 b7 96 ab 49 de 08 80 00  ...I.......I....
1480  b7 96 ab 49 de 08 01 00 7e 02 f6 50 00 00 00 00  ...I....~..P....
```

| Bytes | Meaning |
|---|---|
| `40 00 00 84` | Header of the block: the last one, not compressed, with 132 bytes |
| `01` | Version 1 of the metadata |
| `04 44 65 6d 6f` | Label: `Demo` |
| `03 61 6e 61` | Owner: `ana` |
| `00 00 00 80 00 00 00 00` | Maximum length: 2 GiB |
| `00` | No application data |
| `01` | One blob |
| `0e 2c ... 55 a2` | Its salt |
| `11` `19` | 17 bytes, stored in 25 |
| `00` | Without compressed blocks |
| `01` `01` `01` | One range, that starts in cluster 1 and has 1 cluster |
| `01` `00` `00` `03 61 6e 61` | The root: a directory, with an empty name, no attributes and the owner `ana` |
| `80 00 b7 96 ab 49 de 08` × 3 | Created, modified and accessed |
| `01` | One entry in the root |
| `00` `09 68 ... 78 74` `00` `03 61 6e 61` | A file, `hello.txt`, no attributes and the owner `ana` |
| `80 00 b7 96 ab 49 de 08` × 3 | Created, modified and accessed |
| `01` | Its contents are in blob 1 |
| `00` | Nothing in the recycle bin |
| `7e 02 f6 50` | Tag of the block: a checksum |

## Example: the keys of an encrypted disk

These are values of a real disk with AES-256-GCM, to test the derivation of keys step by step. The password is `correct horse`.

| Step | Value |
|---|---|
| Header, in 64 bytes | `42cd000146696c6520426f7865722046696c65000000019b7ca98c8878636016`<br>`c97f4cc7ae648e746c8aa21300000200010100000000000000000000160e6b31` |
| Iterations | 600,000 |
| Salt of the password | `0ec8c779d68824018ac278c7efe28744c0ac6bfbec75b665a4be82383997b718` |
| **Key from the password** | `1a16fc34e8438ee8ceea6a943e3cd87f236130e0fe18ad7bf6f92a96b1d790e1` |
| Nonce of the master key | `be87fb7d38a8a4b6eb743b5f` |
| Encrypted master key | `80ab140f323458953608ed9dd0d3d55bc0f3e0be5497ad299fe8d933c1def7fa` |
| Tag of the master key | `8ee40faa07a10948cf7c7671f24a76b7` |
| **Master key** | `9b4bd323eff774b93abdc719b0740e4caecbd7f0457ce2ffcad56806651701eb` |
| Salt of the blob | `435df190fa5624555354b0bf9a23c86bff86df8e0d19d228fd4b4f51c119e406` |
| **Key of the blob** | `007d204036afa787e95e7e367628806c9a5a01bb40de8bdaf443fd33a8530c0b` |

And this is the only block of that blob, with the text `Hello, FileBoxer!`:

| Part | Value |
|---|---|
| Nonce | `000000000000000000000000` |
| Header of the block, which is also the associated data | `40000011` |
| Payload | `f532e28a51e935693798a3bd731af30549` |
| Tag | `50626e23cec7ce2ea8d174491df54980` |
