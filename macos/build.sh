#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

# Build a native bundle only for the current Mac. No installation or network.
export PATH="$HOME/.cargo/bin:$PATH"
export MACOSX_DEPLOYMENT_TARGET=14.0
cargo build --release --offline --target-dir target
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
app="$tmp/RARust.app"
res="$app/Contents/Resources"
icons="$tmp/RARust.iconset"
mkdir -p "$app/Contents/MacOS" "$res" "$icons"
cp macos/Info.plist "$app/Contents/"
cp LICENSE-MIT LICENSE-APACHE "$res/"
cp target/release/rarust "$res/rarust"

swift_flags=(-swift-version 6 -parse-as-library -target "$(uname -m)-apple-macosx14.0")
xcrun swiftc "${swift_flags[@]}" -O macos/{Main,Engine,Language,Listing,ArchiveTree,Progress,TransferView,Workspace,PackageArt}.swift \
    -o "$app/Contents/MacOS/RARust"
xcrun swiftc "${swift_flags[@]}" macos/{PackageArt,Icon}.swift -o "$tmp/Icon"
"$tmp/Icon" "$tmp/art.png"
for size in 16 32 128 256 512; do
    sips --resampleWidth "$size" "$tmp/art.png" --out "$icons/icon_${size}x${size}.png" >/dev/null
    sips --resampleWidth "$((2*size))" "$tmp/art.png" --out "$icons/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil --convert icns "$icons" --output "$res/RARust.icns"
codesign --force --sign - "$res/rarust"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"

if [[ -e RARust.app || -L RARust.app ]]; then
    if [[ -L RARust.app || "$(plutil -extract CFBundleIdentifier raw RARust.app/Contents/Info.plist)" != local.rarust.app ]]; then
        echo "Ya existe RARust.app y no pertenece a este proyecto." >&2
        exit 1
    fi
    mv RARust.app "$tmp/old.app"
fi
mv "$app" RARust.app
echo "Aplicación creada en $PWD/RARust.app"
