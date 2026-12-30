#!/usr/bin/env bash
# Test an archive for this checkout, on its target platform.
set -euo pipefail
out=$(cd "${1:?Supply the archive directory}" && pwd -P)
root=$(git rev-parse --show-toplevel)
commit=$(git rev-parse --verify HEAD)
version=$(cargo metadata --no-deps --format-version 1 --locked | jq -er '.packages[0].version')
name="engtrace-$version-$(uname -s)-$(uname -m)"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
tar -xzf "$out/$name.tar.gz"
grep -Fx "$commit" "$name/BUILD.txt"
cmp "$root/LICENSE" "$name/LICENSE"
cmp "$root/Cargo.lock" "$name/Cargo.lock"
test -s "$name/THIRD_PARTY/RUST-COPYRIGHT-library.html"
test -n "$(find "$name/THIRD_PARTY" -name LICENSE-UNICODE -print)"
test -x "$name/engtrace"
mkdir -p local/bin project
install -m 755 "$name/engtrace" local/bin/
export PATH="$PWD/local/bin:$PATH" ENGTRACE_LOG_DIR="$PWD/log"
export ENGTRACE_BIN="$PWD/local/bin/engtrace"
engtrace --version | grep -Fx "engtrace $version"
engtrace --version | grep -Fx "Build commit $commit"
engtrace --root project init --name Example --control 'src/**' >/dev/null
echo '{"id":"read","kind":"need","title":"Read a dial"}' | engtrace --root project save - >/dev/null
engtrace --root project report --output review.html | jq -e '.data.records == 1'
test -s review.html
cargo test --locked --release --test cli --manifest-path "$root/Cargo.toml"
