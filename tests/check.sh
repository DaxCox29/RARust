#!/bin/bash
# Pruebas locales. Argumento opcional: directorio de muestras RAR 5 de confianza.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
if command -v rustup >/dev/null; then
    export PATH="$HOME/.cargo/bin:$(dirname "$(rustup which rustc)"):$PATH"
fi

cargo fmt --check
cargo clippy --offline --locked --all-targets -- -D warnings
cargo test --offline --locked
cargo build --offline --locked --release
python3 tests/interop.py "$@"
python3 tests/enlaces.py
python3 tests/seleccion.py target/release/rarust
python3 tests/progreso.py
if [[ " $* " == *" --extensa "* ]]; then
    python3 tests/legacy.py --extensa
else
    python3 tests/legacy.py
fi
if [[ "$(uname -s)" == Darwin ]] && command -v xcrun >/dev/null; then
    xcrun swiftc -swift-version 6 -parse-as-library macos/{Language,Progress}.swift tests/progreso_macos.swift -o target/progreso_macos
    target/progreso_macos
    xcrun swiftc -O -swift-version 6 -parse-as-library macos/{Language,Engine,Progress,Listing}.swift tests/listado_macos.swift -o target/listado_macos
    target/listado_macos target/release/rarust
fi
