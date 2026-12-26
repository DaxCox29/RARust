# RARust 0.6.0 · Command line and Rust API

[Español](reference.es.md) · [Back to the README](../README.md) · [Engine internals](engine.md) · [Build and test](development.md)

## Command line

Use `./target/release/rarust` after a release build or `./RARust.app/Contents/Resources/rarust` from the macOS application. In the syntax below, `rarust` stands for either path.

```text
rarust c [--format N] [--threads N] [--progress] OUTPUT.rar INPUT ...
rarust l ARCHIVE.rar
rarust t [--threads N] [--progress] ARCHIVE.rar
rarust x [--threads N] [--progress] [SELECTION] ARCHIVE.rar DESTINATION [LIMIT_MiB]
rarust --help
rarust --version
```

Write the command first, then options, then paths. Use `--` to end option parsing before a path starting with two hyphens. Quote paths containing spaces. Run `rarust` alone or pass `-h`, `--help` or `ayuda` for help. `-V` and `--version` print the version.

| Command | Alias | Behavior |
| --- | --- | --- |
| `c` | `crear` | Create a new archive from one or more files or folders. The parent of the output must exist. |
| `l` | `listar` | Read the index and print one tab-separated row per entry in archive order. |
| `t` | `verificar` | Decode all regular files, require CRC32 and check their sizes and checksums without writing an extracted copy. |
| `x` | `extraer` | Restore the whole archive or a selection. The destination is the new directory itself. Its parent must exist. |

| Option | Commands | Values and defaults |
| --- | --- | --- |
| `--format N` | `c` | `3` or `4` for classic RAR, `5` for the default format, `7` for the newer algorithm. |
| `--threads N` | `c`, `t`, `x` | `0` or omitted uses available parallelism, capped at 32. `1` requests serial work. `2` through `32` set a worker limit. |
| `--progress` | `c`, `t`, `x` | Send progress records to standard error. |
| `--include PATH` | `x` | Select a file, link or complete directory tree by its archive path. Repeat to combine items. |
| `--selection-stdin` | `x` | Read individual entry names from standard input. Mutually exclusive with `--include`. |
| `LIMIT_MiB` | `x` | Optional final positional argument. A nonnegative integer, default `65536` MiB, equivalent to 64 GiB. Zero permits zero bytes of regular file data. |

### Select a directory or exact files

Run these commands from the project root after a [release build](development.md). They create a fresh workspace and print its path on the last line.

```sh
rarust=./target/release/rarust
export RARUST_LANG=en
work=$(mktemp -d "${TMPDIR:-/tmp}/rarust.XXXXXX")
"$rarust" c --format 5 --threads 4 "$work/project.rar" src Cargo.toml
"$rarust" l "$work/project.rar"
"$rarust" t --threads 1 --progress "$work/project.rar"
"$rarust" x --include src/read --include Cargo.toml "$work/project.rar" "$work/tree" 64
printf '%s\n' src/main.rs src/lib.rs |
  "$rarust" x --selection-stdin "$work/project.rar" "$work/pair"
"$rarust" x "$work/project.rar" "$work/all"
printf '%s\n' "$work"
```

| Directory | Expected contents |
| --- | --- |
| `tree` | `Cargo.toml` and everything under `src/read/`. The similarly named `src/read.rs` stays out. The output limit is 64 MiB. |
| `pair` | Only `src/main.rs` and `src/lib.rs`, with their parent directory. |
| `all` | The complete `src` tree and `Cargo.toml`. |

Use the exact spelling from `l`, including capitalization and any enclosing folder omitted by the graphical preview. Match paths literally, with `/` separators and no trailing slash. Wildcards have no special meaning to RARust. Quoting paths also prevents the shell from expanding them.

- **Recursive selection** with `--include` recognizes a parent folder even if it exists only as a prefix of member paths. Repeated or overlapping selections produce a single copy of each entry.
- **Exact selection** with `--selection-stdin` accepts one UTF-8 entry name per line, up to 100,000 lines and 32 MiB plus 100,000 bytes. A directory name selects its own record only. Include its children explicitly. The app sends this list after resolving all checkboxes.
- **Failure cases.** An empty list, an empty name or any missing member fails before the destination is created. Every selection requires a valid global index. An unrelated independent file's data can be skipped. Solid predecessors are processed only when needed, with a separate limit equal to the requested output limit.

## Output and automation

The [CLI](../src/main.rs) returns `0` on success, including operations that report warnings. A handled failure returns `1` and sends an error to standard error. Creation, verification and extraction send human-readable summaries to standard output. Examine any warnings, especially when links were skipped or checksums were missing. For structured counts use the Rust API.

### Listing format

`l` prints UTF-8 without a heading. Its four fields are separated by tabs. The first field uses the same identifiers in both languages. This example represents a directory and a three-byte file stored without compression.

```text
carpeta	0	0	demo
archivo	3	3	demo/a.txt
```

| Field | Meaning |
| --- | --- |
| 1 | `archivo` for a file, `carpeta` for a directory, `enlace` for a symbolic link |
| 2 | Original size in bytes from the entry |
| 3 | Packed size in bytes, excluding headers |
| 4 | Full relative path inside the archive |
| 5, optional | DOS or Windows hidden attribute, `0` or `1`. Dot-prefixed names are a separate preview rule. |

### Progress records

With `--progress`, consume standard error while the process runs. Parse only lines beginning with `RARUST` followed by a tab. Keep empty fields, including the last one. Each record has seven UTF-8 fields separated by tabs.

```text
RARUST	work	0	3	1	1	demo/a.txt
```

| Field | Meaning |
| --- | --- |
| 1 | Literal `RARUST` |
| 2 | `scan` while inspecting entries, `work` while processing data, `done` on completion |
| 3–4 | Uncompressed bytes processed and total uncompressed bytes |
| 5–6 | One-based regular file index and regular file count. The index starts at zero before the first file. |
| 7 | Relative entry path, possibly empty during scanning or initialization and empty on completion |

The engine throttles most events to about one every 90 ms. Small files may pass between reports. Directories and links do not contribute to the byte totals. During selective extraction, the counters cover selected regular files. Use `done` and the final process status to identify completion, including zero-byte jobs. The app may hide a name that still appears in CLI output.

### Environment

| Variable | Effect |
| --- | --- |
| `RARUST_LANG=en` | English help, summaries and translated diagnostics. Other values use Spanish. File paths and listing identifiers remain unchanged. |
| `RARUST_LIST_ATTRIBUTES=1` | Add the fifth field to `l`. |
| `RARUST_BILINGUAL_SUMMARY=1` | Return the Spanish summary, a tab and the English summary, allowing the app to switch languages after completion. Warnings can span lines. |

The last two switches are enabled whenever the variable is present. Unset them to disable them. The [Swift bridge](../macos/Engine.swift) sets them for the relevant operation.

## Rust library

To use this checkout from a neighboring Cargo project, add the local dependency in its `Cargo.toml`. Adjust the relative path to match the actual folder name.

```toml
[dependencies]
rarust = { path = "../RARUST" }
```

Put the following program in the neighboring project's `src/main.rs`. Run `cargo run --offline` there with `project.rar` and `restored` both absent. It archives the source and manifest, lists and verifies the archive, then restores and compares just the main source file.

```rust
use rarust::{Format, Progress, ProgressEvent, Selection, Stage};
use std::{fs, io, path::{Path, PathBuf}};

fn main() -> io::Result<()> {
    let archive = Path::new("project.rar");
    let inputs = [PathBuf::from("src"), PathBuf::from("Cargo.toml")];
    rarust::create_with(archive, &inputs, Format::Rar5, 0)?;
    for entry in rarust::list(archive)? {
        println!("{}\t{}", entry.size, entry.name);
    }
    rarust::test(archive)?;

    let paths = [String::from("src/main.rs")];
    let mut report = |e: &ProgressEvent| {
        if e.stage == Stage::Work && e.index > 0 {
            eprintln!("{}/{} {}", e.index, e.files, e.name);
        }
    };
    let summary = rarust::extract_selected_progress(
        archive,
        Path::new("restored"),
        64_u64 * 1024 * 1024,
        0,
        Selection::Exact(&paths),
        &mut Progress::new(&mut report),
    )?;
    assert_eq!(summary.files, 1);
    assert_eq!(fs::read("src/main.rs")?, fs::read("restored/src/main.rs")?);
    assert!(!Path::new("restored/Cargo.toml").exists());
    Ok(())
}
```

### Public operations

The [library root](../src/lib.rs) re-exports these functions. Operations return `std::io::Result<Summary>` except `list`, which returns `std::io::Result<Vec<Entry>>`. Paths are `&Path`, inputs are `&[PathBuf]`, thread counts are `usize` and **library limits are in bytes** (`u64`).

| Function | Arguments in order |
| --- | --- |
| `create` | archive, inputs. Uses `Format::Rar5` and automatic threads. |
| `create_with` | archive, inputs, format, threads |
| `create_progress` | archive, inputs, format, threads, progress |
| `list` | archive |
| `test` | archive |
| `test_with` | archive, threads |
| `test_progress` | archive, threads, progress |
| `extract` | archive, destination, limit |
| `extract_with` | archive, destination, limit, threads |
| `extract_progress` | archive, destination, limit, threads, progress |
| `extract_selected_progress` | archive, destination, limit, threads, selection, progress |

- `Format` offers `Classic`, `Rar5` and `Rar7`. The reader detects the format automatically.
- `Selection::All` restores the entire archive. `Selection::Include(&names)` uses recursive matching. `Selection::Exact(&names)` matches individual entries. Both borrow a slice of `String`.
- Pass `&mut Progress::default()` for silent operation. `Progress::new` borrows a mutable callback accepting `&ProgressEvent`. Events expose `stage`, `done`, `total`, `index`, `files` and `name`. Stages are `Stage::Scan`, `Stage::Work` and `Stage::Done`. Callbacks run on the coordinating thread.

### Reading the result

`Entry` exposes `name`, `format`, `directory`, `hidden`, `link`, `size`, `packed`, `method`, `crc` and `solid`. The optional `link` contains the literal target path. The optional `crc` is the stored CRC32. A successful listing does not verify every data stream.

| `Summary` fields | Interpretation |
| --- | --- |
| `files`, `directories` | Regular files and explicit directory entries in scope. Parent directories created implicitly have no separate entry. |
| `links`, `blocked_links` | All links in scope and the subset that cannot be restored. After extraction their difference gives the restored count. |
| `first_blocked`, `first_blocked_absolute` | Optional first skipped link and target description, plus whether its target begins with `/`. |
| `original` | Sum of uncompressed regular file sizes in scope, in bytes. |
| `archive` | Whole archive size for full operations. For a selection, sum of the selected entries' packed sizes without headers. |
| `without_crc` | Number of regular files without a recorded CRC32. Full verification refuses these archives. |
| `system_reader` | Whether the classic PPMd path used the system reader. |

Creation and extraction require unused destinations. On a processing failure, RARust attempts to remove the partial output it created. After an interrupted process, check the destination before retrying. See [writing](../src/write.rs), [reading](../src/read.rs), [selection](../src/read/selection.rs) and [progress](../src/progress.rs) for implementation details.
