# RARust 0.6.0 · Building, testing and benchmarking

[Español](development.es.md) · [Back to the README](../README.md) · [Engine internals](engine.md) · [CLI and Rust API](reference.md)

Run the commands from the directory containing [Cargo.toml](../Cargo.toml). Building the engine and running the test suite work offline with the required tools installed. Only the optional performance comparisons invoke the official RAR executable.

## Build the command-line tool

Use Rust 1.89 or later with Cargo and a native linker. The crate uses Rust 2024 and the standard library. [Cargo.lock](../Cargo.lock) lists the project itself as its only package.

```sh
cargo build --release --offline --locked
./target/release/rarust --version
```

The expected version is `RARust 0.6.0`. The test and benchmark scripts look for this release binary under `target/release/`. If you set a custom Cargo target directory, use `--target-dir target` when building for those scripts.

## Build the macOS application

Use macOS 14 or later with Apple developer tools that provide Swift 6 and the macOS SDK. Check the active toolchain with `xcrun swiftc --version`.

```sh
bash macos/build.sh
codesign --verify --deep --strict RARust.app
./RARust.app/Contents/Resources/rarust --version
```

[The build script](../macos/build.sh) targets the current architecture, builds the release engine, compiles SwiftUI, generates the icon, then signs and checks the bundle locally. It **replaces the project's existing RARust.app** after validating its identifier. The result uses an ad hoc signature. Keep the bundle intact so the app can find the engine in `Contents/Resources`. Rebuild the bundle after changing Rust code to update its embedded copy.

## Run the checks

For the Rust unit tests alone, run `cargo test --offline --locked`. For the full suite, add rustfmt, Clippy, Python 3.9 or later and `bsdtar` with classic RAR and RAR 5 support. On macOS with `xcrun`, the suite also compiles Swift 6 tests.

```sh
bash tests/check.sh
```

[The test script](../tests/check.sh) stops at the first failed command. It checks formatting, treats Clippy warnings as errors, runs the Rust tests and builds a release binary. Integration tests compare extracted trees with `bsdtar`, exercise symbolic links, check selective extraction and validate progress events. Swift tests cover both languages, time estimates, folder selection and large archive listings.

Use `bash tests/check.sh --extensa` for additional size, distance and block-boundary cases. To include your own **trusted** samples, replace the paths below with directories containing `.rar` files directly inside them.

```sh
bash tests/check.sh --extensa /path/to/rar5-samples
python3 tests/legacy.py --extensa /path/to/rar34-samples
```

[The modern tests](../tests/interop.py) compare the extracted names and file contents against `bsdtar`. [The classic tests](../tests/legacy.py) list, verify and extract the supplied samples with RARust. The second command expects a release build. To isolate the selection tests, run `python3 tests/seleccion.py target/release/rarust`.

## Read the historical results

The saved reports cover **earlier releases** on an Apple M5 with RAR 7.30. Performance for 0.6.0 requires a new run. Both HTML reports are in Spanish.

| Dataset | Release and measurements | Files |
| --- | --- | --- |
| Three synthetic files of 1, 2 and 3 decimal GB | RARust 0.3.0, one timed run per size and configuration | [Report](../benchmarks/Grandes.html) · [CSV](../benchmarks/grandes.csv) · [JSON](../benchmarks/grandes.json) · [Formats](../benchmarks/formatos.csv) |
| 104 MiB of text, binary data, noise and small files | RARust 0.1.0, five timed runs per case | [Report](../benchmarks/Velocidad.html) · [CSV](../benchmarks/mediciones.csv) · [JSON](../benchmarks/resultados.json) |

For example, the 104 MiB test measured **68.64 MiB/s** for single-thread RARust compression. RAR reached **48.40 MiB/s** with one thread and a 256 KiB dictionary, and **77.25 MiB/s** with automatic settings. Changing the RAR configuration changes the comparison.

On the 6 GB dataset, automatic RARust compression took **10.51 s** and produced **2.72 GB** of archives. Automatic RAR took **72.69 s** and produced **2.14 GB**. To compare extraction, hold the input archive fixed. Across the three RARust archives, RARust took **4.76 s** and RAR **18.01 s**. Across the three RAR archives, RARust took **29.53 s** and RAR **6.55 s**. These readings depend on the workload, archive layout, machine and settings.

## Repeat a comparison on macOS

Install the official `rar` command separately on your `PATH` and build RARust in release mode. The large-file and format scripts also accept `--rar /absolute/path/to/rar`. Allow about 20 GB of free space for the large-file tests.

**Save a copy of any reports you want to keep.** The scripts replace the corresponding files in `benchmarks/`. The large-file test saves partial results during the run. The HTML generators read saved measurements and replace the HTML files without launching either compression tool.

| Task | Command | Output in `benchmarks/` |
| --- | --- | --- |
| Quick check, 32 MB per format | `python3 tests/formatos.py` | Terminal output only |
| Measure 1, 2 and 3 GB | `python3 tests/grandes.py --repeticiones 1` | `grandes.json`, `grandes.csv` |
| Add classic and RAR 7 results | `python3 tests/formatos.py --grandes` | `formatos.csv` |
| Render the large-file report | `python3 benchmarks/grandes.py` | `Grandes.html` |
| Measure the mixed 104 MiB dataset | `python3 tests/velocidad.py --repeticiones 5` | `resultados.json`, `mediciones.csv` |
| Render the mixed-data report | `python3 benchmarks/informe.py` | `Velocidad.html` |

Run the large-file steps in table order. [The format test](../tests/formatos.py) requires a completed [large-file run](../tests/grandes.py) with matching binary hashes. It recreates the same inputs, checks their SHA-256 hashes and times both readers on each archive created by RARust. Keep both executables unchanged between these steps.

The large-file test warms up with 10 MB, rotates execution order and records elapsed time and CPU time separately. RARust uses RAR 5 and a 256 KiB dictionary. RAR uses normal compression with solid mode off. Automatic RAR chooses its own dictionary. Single-thread RAR uses 256 KiB for compression. Cross-extraction runs once per size on the first pass.

Data generation and SHA-256 checks take place outside the timed commands. The reports divide original MiB by elapsed seconds. For repeated runs, they sum the median times for each dataset before computing total throughput. Increase `--repeticiones` to assess variation.
