#!/usr/bin/env bash
# Test an archive for this checkout, on its target platform.
# Verifies archive hygiene, notices, independent installation of etra and etrad,
# Python stdlib tools/qualification, macOS app bundle, and clean rebuilds from shipped source.
set -euo pipefail

out=$(cd "${1:?Supply the archive directory}" && pwd -P)
root=$(git rev-parse --show-toplevel)
commit=$(git rev-parse --verify HEAD)
version=$(cargo metadata --no-deps --format-version 1 --locked | jq -er '.packages[] | select(.name == "etra") | .version')
service_version=$(cargo metadata --no-deps --format-version 1 --locked --manifest-path "$root/service/Cargo.toml" | jq -er '.packages[] | select(.name == "etrad") | .version')
if [ "$version" != "$service_version" ]; then
    echo "Package version mismatch: etra=$version etrad=$service_version" >&2
    exit 1
fi

python3 -c 'import sys; assert sys.version_info >= (3, 11), f"Python 3.11+ required, got {sys.version}"'

name="etra-$version-$(uname -s)-$(uname -m)"
archive="$out/$name.tar.gz"
test -f "$archive"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
tmp=$(cd "$tmp" && pwd -P)
cd "$tmp"

# Reject unsafe entries, missing source and leaked private paths before extraction.
python3 -B "$root/scripts/check-contents.py" "$archive" "$name"
tar -xzf "$archive"

# Verify BUILD.txt, locks and notices.
test "$(sed -n '1p' "$name/BUILD.txt")" = "$name"
test "$(sed -n '2p' "$name/BUILD.txt")" = "$commit"
cmp "$root/LICENSE" "$name/LICENSE"
cmp "$root/Cargo.lock" "$name/Cargo.lock"
cmp "$root/service/Cargo.lock" "$name/service/Cargo.lock"
test -s "$name/THIRD_PARTY/RUST-COPYRIGHT-library.html"
test -n "$(find "$name/THIRD_PARTY" -name LICENSE-UNICODE -print)"
test -n "$(find "$name/THIRD_PARTY" -maxdepth 1 -type d -name 'rusqlite-*' -print)"
test -n "$(find "$name/THIRD_PARTY" -maxdepth 1 -type d -name 'libsqlite3-sys-*' -print)"

test -x "$name/etra"
test -x "$name/etrad"

check_darwin_deps() {
    local bin="$1"
    local bad
    bad=$(otool -L "$bin" | tail -n +2 | grep -E '(/opt/homebrew/|/usr/local/|/Users/|/tmp/)' || true)
    if [ -n "$bad" ]; then
        echo "Unexpected non-system library reference in $bin:" >&2
        printf '%s\n' "$bad" >&2
        exit 1
    fi
}

verify_app() {
    local app="$1"
    local expected_etrad="$2"
    test -d "$app"
    local plist="$app/Contents/Info.plist"
    test -f "$plist"
    plutil -lint "$plist" >/dev/null
    local app_ver app_commit app_exec bundled
    app_ver=$(plutil -convert json -o - "$plist" | jq -er '.CFBundleShortVersionString')
    test "$app_ver" = "$version" || { echo "App version mismatch: $app_ver != $version" >&2; exit 1; }
    app_commit=$(plutil -convert json -o - "$plist" | jq -er '.ETRABuildCommit')
    test "$app_commit" = "$commit" || { echo "App commit mismatch: $app_commit != $commit" >&2; exit 1; }
    app_exec=$(plutil -convert json -o - "$plist" | jq -er '.CFBundleExecutable')
    test -x "$app/Contents/MacOS/$app_exec"
    bundled="$app/Contents/MacOS/etrad"
    test -x "$bundled" || { echo "Missing executable Contents/MacOS/etrad inside $app" >&2; exit 1; }
    cmp "$expected_etrad" "$bundled"
    "$bundled" --version | grep -Fx "etrad $version"
    codesign --verify --deep --strict "$app"
    check_darwin_deps "$app/Contents/MacOS/$app_exec"
    check_darwin_deps "$bundled"
}

# Verify shipped macOS app bundle and signed standalone executables before expensive rebuilds.
if [ "$(uname -s)" = "Darwin" ]; then
    codesign --verify --strict "$PWD/$name/etra"
    codesign --verify --strict "$PWD/$name/etrad"
    verify_app "$PWD/$name/ETRA.app" "$PWD/$name/etrad"
    check_darwin_deps "$PWD/$name/etra"
    check_darwin_deps "$PWD/$name/etrad"
else
    test ! -e "$PWD/$name/ETRA.app"
fi

# Install both executables outside the checkout and archive tree.
mkdir -p local/bin project service-smoke/tree
install -m 755 "$name/etra" local/bin/etra
install -m 755 "$name/etrad" local/bin/etrad
export PATH="$PWD/local/bin:$PATH"
export ETRA_LOG_DIR="$PWD/log"
export PYTHONDONTWRITEBYTECODE=1
unset ETRA_LOG ETRA_ACTOR
export ETRA_BIN="$PWD/local/bin/etra"
export ETRAD_BIN="$PWD/local/bin/etrad"

# 1. Independently exercise installed etra compatibility CLI.
etra --version | grep -Fx "etra $version"
etra --version | grep -Fx "Build commit $commit"
etra --root project init --name Example --control 'src/**' >/dev/null
test -d project/.engtrace
echo '{"id":"read","kind":"need","title":"Read a dial"}' | etra --root project save - >/dev/null
etra --root project report --output review.html | jq -e '.data.records == 1'
test -s review.html

# 2. Independently exercise installed etrad service binary.
etrad --version | grep -Fx "etrad $version"
printf 'hello\n' > service-smoke/tree/a.txt
etrad create service-smoke/store | jq -e '.protocol == 1 and (.project | type == "string")' >/dev/null
cp_id=$(etrad open service-smoke/store capture base service-smoke/tree --request-id smoke-1 | jq -er '.checkpoint')
etrad open service-smoke/store restore "$cp_id" service-smoke/restored >/dev/null
cmp service-smoke/tree/a.txt service-smoke/restored/a.txt

# 3. Open a verified migration in a new T3 writer using only the installed service.
migrate="$PWD/$name/migration/etra-migrate"
bridge="$PWD/$name/integrations/t3/bridge/etra-t3"
copy_id=$("$migrate" plan service-smoke/store service-smoke/tree working session | jq -er '.copy_id')
checkpoint=$("$migrate" copy session --approve "$copy_id" | jq -er 'select(.stage == "verified") | .checkpoint')
export T3_ETRA_REGISTRY="$PWD/service-smoke/registry.sqlite"
"$bridge" bind --project-id smoke --store "$PWD/service-smoke/store" \
    --checkpoint "$checkpoint" --workspaces "$PWD/writers" --etrad "$ETRAD_BIN" >/dev/null
writer=$(echo '{"op":"prepare","project_id":"smoke","thread_id":"first"}' | "$bridge" | jq -er 'select(.managed) | .cwd')
cmp service-smoke/tree/a.txt "$writer/a.txt"
unset T3_ETRA_REGISTRY

# Run offline tool tests before any local builds can mask a missing binary.
python3 -B "$root/scripts/check-python.py" --archive-qualification "$PWD/$name"

# 4. Verify the archive builds etra from its shipped source and passes the CLI suite against installed ETRA_BIN.
CARGO_TARGET_DIR="$tmp/rebuild-etra" \
    cargo build --release --locked --manifest-path "$PWD/$name/Cargo.toml"
"$tmp/rebuild-etra/release/etra" --version | grep -Fx "etra $version"
CARGO_TARGET_DIR="$tmp/rebuild-etra" \
    cargo test --locked --release --test cli --manifest-path "$PWD/$name/Cargo.toml"

# 5. Verify the archive builds etrad from its shipped source and passes all service tests against installed ETRAD_BIN.
CARGO_TARGET_DIR="$tmp/rebuild-etrad" \
    cargo build --release --locked --manifest-path "$PWD/$name/service/Cargo.toml"
"$tmp/rebuild-etrad/release/etrad" --version | grep -Fx "etrad $version"
CARGO_TARGET_DIR="$tmp/rebuild-etrad" \
    cargo test --locked --release --tests --manifest-path "$PWD/$name/service/Cargo.toml"

# 6. Verify clean rebuild of ETRA.app from shipped mac/ and service/ sources on macOS.
if [ "$(uname -s)" = "Darwin" ]; then
    rebuilt_etrad="$tmp/rebuild-etrad/release/etrad"
    codesign --force --sign - "$rebuilt_etrad"
    codesign --verify --strict "$rebuilt_etrad"
    mkdir -p "$tmp/rebuild-mac-src" "$tmp/rebuild-mac-out"
    cp -R "$PWD/$name/mac" "$tmp/rebuild-mac-src/mac"
    cp -R "$PWD/$name/service" "$tmp/rebuild-mac-src/service"
    (
        cd "$tmp/rebuild-mac-src"
        ETRA_VERSION="$version" ETRA_BUILD_COMMIT="$commit" \
            bash mac/build.sh "$tmp/rebuild-mac-out" "$rebuilt_etrad"
    )
    verify_app "$tmp/rebuild-mac-out/ETRA.app" "$rebuilt_etrad"
fi
