#!/bin/bash
set -euo pipefail

if [[ $# != 2 || "$2" != /* || ! -x "$2" ]]; then
    echo "Usage: bash mac/build.sh OUTPUT_DIR /absolute/path/to/etrad" >&2
    exit 2
fi
root="$(cd "$(dirname "$0")" && pwd -P)"
mkdir -p "$1"
out="$(cd "$1" && pwd -P)"
if [[ -e "$out/ETRA.app" || -L "$out/ETRA.app" ]]; then
    echo "Choose an output directory without an existing ETRA.app." >&2
    exit 1
fi
stage="$(mktemp -d "$out/.etra-build.XXXXXXXX")"
trap 'rm -rf "$stage"' EXIT
contents="$stage/ETRA.app/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources" "$stage/ETRA.iconset"
cp "$root/Info.plist" "$contents/"
version="${ETRA_VERSION:-$(awk -F'"' '/^version = / {print $2; exit}' "$root/../service/Cargo.toml")}"
plutil -replace CFBundleShortVersionString -string "$version" "$contents/Info.plist"
if [[ -n "${ETRA_BUILD_COMMIT:-}" ]]; then
    plutil -insert ETRABuildCommit -string "$ETRA_BUILD_COMMIT" "$contents/Info.plist"
fi
cp "$root/../service/examples/engineering/power/etra.json" "$contents/Resources/"
helper="$contents/MacOS/etrad"
cp "$2" "$helper"
# Intel linkers can leave the helper unsigned. Preserve an existing signature.
if ! codesign --display "$helper" 2>/dev/null; then
    codesign --sign - "$helper"
fi
codesign --verify --strict "$helper"
xcrun swift "$root/Tools/Icon.swift" "$stage/ETRA.iconset"
iconutil -c icns "$stage/ETRA.iconset" -o "$contents/Resources/ETRA.icns"
xcrun swiftc -swift-version 6 -target "$(uname -m)-apple-macosx14.0" -parse-as-library -whole-module-optimization \
    "$root"/*.swift -o "$contents/MacOS/ETRA"
codesign --force --sign - "$stage/ETRA.app"
mv "$stage/ETRA.app" "$out/"
echo "$out/ETRA.app"
