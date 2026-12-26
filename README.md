# RARust 0.6.0

**English** · [Español](README.es.md) · [License](#license)

Create, browse, verify and extract **RAR 3/4, RAR 5 and RAR 7** archives on your Mac. RARust provides a SwiftUI app, a command-line tool and a Rust library. You can restore a single file, combine folders and individual files, or extract the whole archive.

The compressor is written in Rust using the standard library. The app processes files locally. It runs the bundled `rarust` executable, with no RAR, WinRAR or UnRAR installation required. Some classic PPMd archives use the system's `/usr/bin/bsdtar` for decoding.

| Guide | What you'll find |
| --- | --- |
| [How the engine works](docs/engine.md) | A worked compression example, the archive layout, decoding, checksums and parallel processing |
| [Command line and Rust API](docs/reference.md) | Commands, flags, selection rules, progress events, exit status and library examples |
| [Building, testing and measuring performance](docs/development.md) | Prerequisites, macOS packaging, tests, benchmark methodology and historical results |

## Start on macOS

Open `RARust.app` from the project folder. The local build targets Apple Silicon and macOS 14 or later. It is signed locally and has not been notarized by Apple. If you only have the source, follow the [build guide](docs/development.md).

The app starts in Spanish. Click the gear **Configuración** or press **⌘,** while idle. Choose **English** under **Idioma**. RARust remembers both the language and the **Show hidden files** setting.

### Create an archive

1. Choose **Compress**. Drop files or folders into the window or click **Choose files or folders…**.
2. Start with **RAR 5** and **Automatic** CPU threads. For older readers, choose **RAR 3/4 Classic**. Choose **RAR 7** when the receiving reader supports it.
3. Click **Compress…**, choose a new name and save. Click **Show in Finder** to locate the result.

Each input keeps its last path component. Adding `work/photos` and `personal/photos` together gives two top-level folders named `photos`. Rename one or select their parent folders to keep the paths distinct.

### Restore exactly what you need

1. Choose **Extract** and open one `.rar` file. Click a folder name or chevron to expand it.
2. Check the files and folders to restore. Checking a folder includes its entire subtree, **including hidden items**. Uncheck individual children to exclude them. A dash in a checkbox means only part of that folder is selected.
3. Choose **Extract selection…** and pick a parent folder. With no boxes checked, the button reads **Extract all…**.
4. After a partial extraction, **Back to archive** lets you make a new selection without reopening the archive.

Collapsing folders or hiding files preserves existing checkmarks. **Deselect all** clears them. The unselected view counts entries at the displayed level. Once you select something, the count includes marked entries at every depth, including explicit directory records.

**Where did my file go?** The preview opens inside a single enclosing folder when it has visible children. Extraction keeps the full path. If `photos.rar` contains `photos/trip/sea.jpg` and you choose `Downloads`, the app creates `Downloads/photos/photos/trip/sea.jpg`. If `Downloads/photos` already exists, the new folder starts at `photos 2`. The CLI lets you name the destination yourself.

### Verify a backup

Click **Verify** to check the **entire** archive, even when only a few items are marked. RARust checks the headers, decodes regular files without saving them and compares their sizes and CRC32 checksums with the recorded values.

**Integrity verified** means these checks passed. A file left out when the archive was created cannot be detected this way. For a backup, also inspect the listing and try restoring an important file. If a regular file has no CRC32, full verification fails. Extraction can still succeed with a warning.

## Try it in Terminal

From the project root, run the following example with Rust 1.89 or later and Cargo. It creates a temporary directory, archives the project's `src` folder and `Cargo.toml`, verifies the archive and restores just one file. A successful `cmp` produces no output.

```sh
cargo build --release --locked --offline
rarust=./target/release/rarust
export RARUST_LANG=en
work=$(mktemp -d "${TMPDIR:-/tmp}/rarust.XXXXXX")
"$rarust" c --format 5 --threads 0 "$work/demo.rar" src Cargo.toml
"$rarust" l "$work/demo.rar"
"$rarust" t "$work/demo.rar"
"$rarust" x --include src/lib.rs "$work/demo.rar" "$work/restore"
cmp src/lib.rs "$work/restore/src/lib.rs"
printf '%s\n' "$work"
```

If you already have the macOS app, replace the first two lines with `rarust=./RARust.app/Contents/Resources/rarust`. New archives and extraction destinations must have unused names. See the [reference](docs/reference.md) for multiple selections, size limits and automation.

## How the engine works

1. **Scan.** RARust walks the input tree, validates relative paths and collects sizes and link targets. It reads file contents as it processes them.
2. **Compress.** The encoder splits each file into blocks of up to 256 KiB. LZ matching replaces repeated bytes with a distance and length. Huffman coding gives shorter bit patterns to common symbols. Files smaller than 24 bytes, and files that would gain no space from compression, are stored verbatim.
3. **Write.** Workers prepare blocks or batches of small entries in parallel. A coordinator writes them in order, records sizes and CRC32 checksums, then closes the archive. The writer creates non-solid archives, so each file can be decoded independently of the others.
4. **Open and restore.** The reader builds an index from the headers. It skips unrelated independent data, rebuilds the selected files and checks their sizes and available checksums. For a solid archive, earlier files may supply the compression history needed to decode a later file. RARust processes this history without saving those files.

During a transfer, the ring tracks uncompressed bytes. The estimate uses average speed since data processing started. Scanning, solid history and final checks can take extra time. More threads help most when blocks can be decoded independently. The [engine guide](docs/engine.md) traces these decisions into the source.

## Compatibility and limits

All choices produce `.rar` files. The format describes the encoding inside the archive. A newer program can still create an archive using an older encoding.

| Format | Writer | Reader |
| --- | --- | --- |
| RAR 3/4 Classic | `--format 3` and `4` select the same classic format | Stored data, classic LZ, supported solid streams, some PPMd archives and selected filters |
| RAR 5 | Default, compression algorithm version 0 | Methods 0–5, supported solid groups, Delta, x86 and ARM filters |
| RAR 7 | Modern container, compression algorithm version 1 | Extended distance tables, fractional dictionary sizes and the compatible table variant |

- **Scope.** Password-protected, multi-volume and self-extracting archives, Windows redirections and some older filters or PPMd combinations are unsupported.
- **Size.** The app and CLI default to 64 GiB of regular file output. The CLI can set a different limit in MiB. Partial extraction applies the limit separately to selected output and required solid history.
- **Index.** Up to 100,000 entries, 32 MiB of names and link targets combined, 4,096 UTF-8 bytes per path and 128 path components. The destination filesystem can impose tighter limits.
- **Metadata.** RARust restores regular file modification times when available. Original permissions, ownership, extended attributes and ACLs are not restored. An extracted script may need its executable permission set again.

### Hidden files and symbolic links

The gear menu controls the visibility of dot-prefixed names, `__MACOSX` and entries carrying the Windows or DOS hidden attribute. The filter affects the preview and file pickers. A folder still includes its hidden contents when compressed or extracted.

To store a Unix symbolic link, add its containing folder. RARust records the target path without copying the target's contents. On extraction it writes files first and restores eligible links last. A link selected on its own can point to a missing file if that file was left out.

Internal relative links can be restored. On macOS, `bin/python3` can also point to `/usr/bin/python3` or `/Library/Developer/CommandLineTools/usr/bin/python3` if the installed executable passes path, ownership and permission checks. RARust reports skipped links and retains their paths in the archive. See [link handling](src/paths.rs).

## Troubleshooting

| Symptom | What to do |
| --- | --- |
| The preview shows a few folders but the selection counts thousands of items | Expand the folders and enable **Show hidden files** to inspect the descendants. |
| The output already exists | Choose a fresh archive name or a new extraction directory. |
| A path is rejected | Check for duplicate names after lowercasing, absolute paths, empty components, `.`, `..`, control characters, colons or backslashes in the normalized entry name. |
| CRC32 mismatch or unexpected end of input | Verify the original, obtain a fresh copy if possible and retry. A damaged independent entry may still allow other files to be recovered. |
| An archive is larger than its inputs | Small or already compressed files may save no space. Each entry also needs a header. |
| CPU usage is low during extraction | Classic and solid streams are decoded in order. Some modern blocks also depend on earlier data. |

## Further reading

The project's format references include the [RARLAB format description](https://www.rarlab.com/technote.htm) and independent notes on [classic RAR](https://github.com/bitplane/rar-research/blob/master/doc/RAR15_40_FORMAT_SPECIFICATION.md) and [RAR 5 and 7](https://github.com/bitplane/rar-research/blob/master/doc/RAR5_FORMAT_SPECIFICATION.md). The optional benchmarks use a separate [RAR command-line tool](https://www.rarlab.com/download.htm) with its own [terms](https://www.rarlab.com/license.htm).

## License

You may use the RARust engine, CLI, macOS app and documentation under **either the [MIT License](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE)**. You choose which license to follow. Both allow personal and commercial use, modification and redistribution. When sharing copies, follow the terms of your chosen license, including its notice requirements.

External tools such as `rar` and `bsdtar` have their own licenses.
