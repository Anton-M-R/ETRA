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

# Verify tar structure before extraction: single top-level directory, no forbidden entries.
tar -tzf "$archive" > "$tmp/listing.txt"
python3 -B - "$name" "$tmp/listing.txt" <<'PY'
import pathlib
import sys

prefix = sys.argv[1]
listing = pathlib.Path(sys.argv[2]).read_text().splitlines()
if not listing:
    sys.exit("Archive is empty")
forbidden_names = {
    ".DS_Store", ".git", ".env", "__pycache__", ".venv", ".ruff_cache",
    ".pytest_cache", ".build", "target",
}
for entry in listing:
    if entry.startswith("/") or ".." in pathlib.PurePosixPath(entry).parts:
        sys.exit(f"Unsafe archive path: {entry}")
    if entry != prefix and not entry.startswith(prefix + "/"):
        sys.exit(f"Archive entry outside top-level directory {prefix}: {entry}")
    parts = pathlib.PurePosixPath(entry).parts[1:]
    for part in parts:
        if part in forbidden_names or part.startswith("._") or part.endswith((".pyc", ".pyo")):
            sys.exit(f"Forbidden archive entry: {entry}")
PY

tar -xzf "$archive"

# Verify BUILD.txt, locks, notices and required directories.
test "$(sed -n '1p' "$name/BUILD.txt")" = "$name"
test "$(sed -n '2p' "$name/BUILD.txt")" = "$commit"
cmp "$root/LICENSE" "$name/LICENSE"
cmp "$root/Cargo.lock" "$name/Cargo.lock"
cmp "$root/service/Cargo.lock" "$name/service/Cargo.lock"
test -s "$name/THIRD_PARTY/RUST-COPYRIGHT-library.html"
test -n "$(find "$name/THIRD_PARTY" -name LICENSE-UNICODE -print)"
test -n "$(find "$name/THIRD_PARTY" -maxdepth 1 -type d -name 'rusqlite-*' -print)"
test -n "$(find "$name/THIRD_PARTY" -maxdepth 1 -type d -name 'libsqlite3-sys-*' -print)"

for dir in src tests docs examples service/src service/tests service/docs service/examples agents worker mac qualification; do
    test -d "$name/$dir" || { echo "Missing directory in archive: $dir" >&2; exit 1; }
    test -n "$(find "$name/$dir" -type f -print -quit)" || { echo "Empty directory in archive: $dir" >&2; exit 1; }
done
test -f "$name/service/Cargo.toml"
test -f "$name/mac/build.sh"
test -f "$name/qualification/journey.py"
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

# Verify no text files or metadata leak developer or user project paths.
python3 -B - "$name" "$HOME" <<'PY'
import pathlib
import re
import sys

root = pathlib.Path(sys.argv[1])
home = sys.argv[2]
pattern = re.compile(r"/(?:Users|home)/[A-Za-z0-9._-]+")
skip_ext = {".png", ".jpg", ".jpeg", ".icns", ".bin", ".gif", ".pdf", ".zip", ".gz"}

for path in sorted(root.rglob("*")):
    if not path.is_file() or path.is_symlink():
        continue
    rel = path.relative_to(root)
    if rel.as_posix() in {"etra", "etrad"} or path.suffix.lower() in skip_ext:
        continue
    if len(rel.parts) >= 3 and rel.parts[0] == "ETRA.app" and rel.parts[1] == "Contents" and rel.parts[2] == "MacOS":
        continue
    raw = path.read_bytes()
    if b"\x00" in raw:
        continue
    text = raw.decode("utf-8", errors="replace")
    if home and home in text:
        sys.exit(f"Leaked HOME path in {rel}")
    for match in pattern.finditer(text):
        found = match.group(0)
        if found == "/home/supervisor" and rel.parts and rel.parts[0] == "worker":
            continue
        if found == "/Users/owner" and rel.as_posix() == "service/tests/agents.rs":
            continue
        sys.exit(f"Leaked user path {found!r} in {rel}")
PY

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

# 3. Verify the archive builds etra from its shipped source and passes the CLI suite against installed ETRA_BIN.
CARGO_TARGET_DIR="$tmp/rebuild-etra" \
    cargo build --release --locked --manifest-path "$PWD/$name/Cargo.toml"
"$tmp/rebuild-etra/release/etra" --version | grep -Fx "etra $version"
CARGO_TARGET_DIR="$tmp/rebuild-etra" \
    cargo test --locked --release --test cli --manifest-path "$PWD/$name/Cargo.toml"

# 4. Verify the archive builds etrad from its shipped source and passes all service tests against installed ETRAD_BIN.
CARGO_TARGET_DIR="$tmp/rebuild-etrad" \
    cargo build --release --locked --manifest-path "$PWD/$name/service/Cargo.toml"
"$tmp/rebuild-etrad/release/etrad" --version | grep -Fx "etrad $version"
CARGO_TARGET_DIR="$tmp/rebuild-etrad" \
    cargo test --locked --release --tests --manifest-path "$PWD/$name/service/Cargo.toml"

# 5. Verify Python stdlib tools (agents/, worker/) and portable qualification (../etrad).
python3 -B "$root/scripts/check-python.py" --archive-qualification "$PWD/$name"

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
