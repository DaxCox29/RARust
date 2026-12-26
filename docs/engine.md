# RARust 0.6.0 · How the engine works

[Español](engine.es.md) · [Back to the README](../README.md) · [CLI and Rust API](reference.md) · [Build and test](development.md)

The macOS app calls the same executable as the terminal. [`main.rs`](../src/main.rs) parses the request and calls the Rust library exported by [`lib.rs`](../src/lib.rs).

Three units explain most of the design. An **entry** is one file, directory or symbolic link. A **block** is a chunk of a compressed file. A **dictionary** is the recent byte history that a decoder can copy from. RARust creates non-solid archives, so starting a new file resets that history. Some archives from other writers share history across files.

```text
Create
  inputs -> validate names and collect metadata -> process each file
             -> encode blocks -> choose compressed or stored -> write in order

Read
  archive -> validate headers and build the index
             |-- list    -> return entries
             |-- verify  -> decode all files -> check sizes and CRC -> discard
             '-- extract -> plan selection -> decode required data
                            -> write selected files -> restore eligible links
```

## From bytes to a compressed file

[`collect` and `Source::append`](../src/write.rs) walk the input tree, sort the children of each directory and record sizes before opening a new output file. The writer records a nested symlink's target text without copying its referent. It rejects a symlink supplied as a top-level input.

The writer makes **one storage decision per file**. Method 0 stores the original bytes. Method 3 uses Lempel–Ziv (LZ) matches and Huffman codes.

| Original file size | Writer behavior |
| --- | --- |
| 0–23 bytes | Store directly. |
| 24 bytes through 256 KiB | Encode a single block in memory. Keep it only if its payload is smaller. |
| Over 256 KiB | Reserve a header, encode successive blocks and sum their packed lengths. Seek back to fill in the final size, method and CRC. |

For example, 1,000,000 bytes produce three input blocks of 262,144 bytes and a last block of 213,568 bytes. If their total encoded size equals or exceeds the input size, the writer rereads the source, overwrites the attempted encoding with the original bytes and checks the size and CRC again. RARust trims any leftover bytes and syncs the finished archive. Headers still occupy space, so a collection of tiny or already compressed files can grow.

### A worked LZ example

Take the ASCII bytes `ABC` repeated 1,000 times, without a trailing newline. The modern encoder can describe these 3,000 bytes with three literals and one copy.

| Input offset | Action | Output so far |
| --- | --- | --- |
| 0–2 | Emit literal bytes `A`, `B`, `C`. | `ABC` |
| 3 | Copy 2,997 bytes from a distance of 3. | `ABCABCABC…` |

The source and destination overlap. Each byte just produced becomes available for the next iteration. This is why a three-byte history can reproduce the rest of the file.

In a test with RARust 0.6.0, the 3,000-byte file `sample.txt` produced a **26-byte payload and an 87-byte RAR 5 archive**. The extra 61 bytes contain the signature and headers. The listing reports the payload size, while Finder reports the size of the complete archive. This deliberately repetitive example illustrates the mechanism. Mixed data will give different results.

To trace the numbers in [`encoder.rs`](../src/encoder.rs), follow `Recent::emit`. For this short distance the encoder subtracts 2 from the length. The call `split(2995, 2)` yields slot 41 and a nine-bit remainder of 435. That gives command symbol `262 + 41 = 303`. The distance uses `split(3 - 1, 1)`, which yields distance slot 2 with no extra bits. The reconstructed file's CRC32 is `0xE6CF8FAA`.

### How the encoder finds and packs matches

1. **Find candidates.** `chains` hashes overlapping groups of three bytes. Each position links to a previous position in the same bucket. The encoder compares the actual bytes before accepting a match.
2. **Choose a match.** The modern search considers up to 32 candidates and matches up to 4,097 bytes. Its score favors longer matches and recently used distances. The [classic search](../src/legacy_write/lz.rs) checks up to 24 candidates and caps matches at 257 bytes. For short matches both encoders can emit one literal if the next position offers a better match.
3. **Record symbols.** Both encoders remember four recent distances and the last match length. Repeated matches have compact commands. Other lengths and distances use a range symbol plus any remaining bits.
4. **Build the tables.** Huffman coding generally gives shorter bit patterns to more frequent symbols. The encoder counts symbols and assigns canonical codes in order of code length and symbol number. It rebuilds overly deep trees with reduced weights to keep codes within 15 bits. A separate 20-symbol alphabet encodes runs of code lengths, including long stretches of zeros.
5. **Write the block.** The writer emits the tables followed by the encoded symbols and extra bits. Each new block starts with its own match search and tables. This permits parallel work and limits the writer's ability to exploit repetition across block boundaries.

## The three output formats

The format selector affects both the archive headers and the compressed stream. The [classic writer](../src/legacy_write.rs) handles RAR 3 and 4 through one code path. RAR 5 and 7 share the [modern container](../src/format.rs). The compression information in each modern file header distinguishes their algorithms.

The writer emits a signature, a main header, one header per entry followed by that entry's payload, and an end header. A directory has no payload. For large modern files the writer reserves enough bytes to encode the original size in the packed-size field. This lets it patch the final header without moving the file data.

| Property | RAR 3/4 | RAR 5 | RAR 7 |
| --- | --- | --- | --- |
| Signature in hex | `52 61 72 21 1A 07 00` | `52 61 72 21 1A 07 01 00` | Same as RAR 5 |
| Version field written | Extraction version 29 | Algorithm 0 | Algorithm 1 |
| Header length | 16-bit field | Variable-length integer | Same as RAR 5 |
| Header check | Low 16 bits of CRC32 | CRC32 of encoded length and fields | Same as RAR 5 |
| Distance alphabet | 60 symbols | 64 symbols | 80 symbols |
| Block boundary | Command 256 and control bits | Flags, byte count and valid bits in last byte | Same as RAR 5 |
| Unix symlink target | Stored payload with CRC32 | Extra header record | Same as RAR 5 |

All three writers use a **256 KiB dictionary**. RAR 7 reserves 16 extra distance symbols, which this writer leaves unused. The reader also recognizes the compatibility flag for version 1 streams using the shorter distance table. The chosen format alone does not predict a smaller archive.

## From a checkbox to an extraction request

1. [Workspace](../macos/Workspace.swift) launches the bundled executable through [Engine](../macos/Engine.swift) on a background task. Opening a RAR runs `l` with the hidden-attribute field enabled.
2. [Listing](../macos/Listing.swift) sorts UTF-8 path keys, adding a trailing slash to directory keys. Paths under a folder then occupy a contiguous range. It can present an implicit directory even if the archive only contains its children.
3. [ArchiveTree](../macos/ArchiveTree.swift) builds rows for expanded folders. Checking a folder marks its entire index range, even if the preview hides some names. Clearing one child removes its range and changes the parent to a mixed state.
4. For partial extraction, Swift converts the marked indices back to exact archive paths and sends those paths through a pipe to `x --selection-stdin`. This avoids the operating system's argument length limit. Full extraction runs `x` without selection flags.
5. [Progress](../macos/Progress.swift) interprets the engine's events. The [transfer view](../macos/TransferView.swift) displays the current file, elapsed time and estimate. It reserves the final percentage point for completion.

## Indexing and selective extraction

[`Archive::open`](../src/read.rs) checks the signature, dispatches to the [classic parser](../src/read/legacy.rs) or modern parser, verifies header checksums and checks that packed data fits inside the archive. It records each entry's name, data offset, sizes, method, dictionary and other metadata. It seeks past regular file payloads. Classic links are an exception because their targets live in the data area.

The entire index must be readable even for partial extraction. This explains why a malformed header can prevent opening the archive, while a damaged payload in an unrelated, unneeded file can go undetected until a full verification.

[`Plan::new`](../src/read/selection.rs) builds two sets of entries in archive order.

- **`selected`** contains the requested entries. Exact names identify individual entries. Recursive selection checks every ancestor at a slash boundary, so selecting `images` includes `images/a.jpg` and leaves `images-old` alone.
- **`needed`** adds compressed predecessors that supply a solid dictionary. A backward pass follows dependencies to the start of each required group. Stored entries, directories and links do not update the LZ dictionary.

Suppose `A` starts a group, `B` and `C` continue it, and `D` starts a new group. Selecting only `C` decodes `A` and `B` into a discard sink, writes `C` and skips `D`. The progress counter covers the selected regular files. Reconstructing the previous history can therefore take time before that counter moves.

## Decoding, integrity and parallelism

The [modern decoder](../src/decoder.rs) reconstructs [Huffman tables](../src/decoder/huffman.rs) and uses a nine-bit lookup for short codes. The [classic decoder](../src/legacy_decode.rs) reads its own [table representation](../src/legacy_decode/tables.rs). Both copy prior bytes through a circular history buffer. Solid continuations require a matching dictionary size.

[Output filters](../src/decoder/filters.rs) transform the outgoing bytes while preserving the history used by later LZ references. The modern decoder supports Delta, x86 and ARM. The [classic filter reader](../src/legacy_decode/filters.rs) recognizes specific x86 and Delta signatures and applies built-in transforms. Unknown filter programs are rejected.

For some classic streams beginning with PPMd, [`ppm::Reader`](../src/read/ppm.rs) invokes `/usr/bin/bsdtar -xOf -`. During partial reads it can feed the helper a temporary stream of just the required entry headers and payloads through a pipe. RARust checks the returned file sizes and CRCs and controls all destination paths. Some mixed or solid PPMd streams remain unsupported.

### What runs concurrently

- [`parallel::ordered`](../src/parallel.rs) allows up to twice the active worker count in outstanding jobs and consumes results in input order. Automatic mode uses the available parallelism capped at 32 workers.
- Compression distributes blocks of large files or batches of at least four consecutive small entries. The coordinator writes the results in order.
- Verification and extraction try parallel decoding for modern method 3 files larger than 256 KiB with a 256 KiB dictionary and multiple workers. A required solid entry makes the decoding pass sequential.
- Independent workers expect fresh tables, the expected block sizes and no prior history or filters. If the attempt returns `Unsupported`, the reader rewinds and retries sequentially. [Progress accounting](../src/progress.rs) avoids counting the same bytes twice. A final CRC mismatch is an error.

### What verification covers

[`Checked`](../src/read.rs) counts decoded bytes and updates [CRC-32/ISO-HDLC](../src/crc.rs) on the final output. Full verification decodes every regular file into a discard sink and requires each file to carry a CRC32. Extraction can write a file with a missing CRC32 and reports a warning. Listing alone checks only the index and associated link metadata. A successful verification checks consistency with the data recorded in the archive. It cannot establish whether the original backup included every intended file.

## Limits and filesystem behavior

| Resource | Limit in this implementation |
| --- | --- |
| Archive entries | 100,000 |
| Entry name | 4,096 UTF-8 bytes and 128 path components |
| Link target | 4,096 UTF-8 bytes |
| Combined names and link targets | 32 MiB |
| Read dictionary | Classic up to 4 MiB, modern up to 8 GiB, allocated as history grows |
| Filter region | Classic up to 256 KiB, modern up to 4 MiB |
| App and CLI extraction default | 64 GiB of selected regular file data. Required unselected solid history has a separate check against the same limit. |

[`paths.rs`](../src/paths.rs) checks relative names, rejects traversal and duplicate names after lowercasing, and creates new files exclusively. Extraction creates the parent directories and regular files before restoring links. Eligible relative links stay within the destination under the engine's path rules. macOS also permits a validated `bin/python3` link to one of two known system interpreter paths. Selecting a link alone can leave it pointing at a missing file.

On Unix the engine requests mode `0600` for files and `0700` for directories. It restores available modification times for regular files. Original permissions are not preserved. On an operation error RARust attempts to remove the new partial archive or extraction directory. A process interruption can still leave partial output.

Password-protected data, split volumes, self-extracting wrappers and unsupported redirections fall outside this implementation. See the [integration tests](../src/tests.rs) and [selection tests](../tests/seleccion.py) for runnable examples of the supported cases and expected failures.
