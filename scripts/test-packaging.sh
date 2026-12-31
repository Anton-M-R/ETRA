#!/usr/bin/env bash
# Self-contained contract tests for scripts/package.sh and scripts/check-archive.sh
# against the actual workspace sources. Always runs in a disposable scratch directory
# and never touches live .git, dist/ or target/.
set -euo pipefail
export COPYFILE_DISABLE=1

if [ $# -ne 0 ]; then
    echo "Usage: bash scripts/test-packaging.sh" >&2
    exit 2
fi

root=$(git rev-parse --show-toplevel)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
tmp=$(cd "$tmp" && pwd -P)

pass() { printf 'PASS: %s\n' "$1"; }
fail() { printf 'FAIL: %s\n' "$1" >&2; exit 1; }

assert_no_string_leak() {
    local bin="$1"
    local needle="$2"
    local label="$3"
    local hits
    hits=$(strings "$bin" | grep -F -- "$needle" || true)
    if [ -n "$hits" ]; then
        fail "Binary $bin leaks $label path"
    fi
}

# 0. Self-test: verify shell script syntax individually and confirm leak detector catches embedded HOME.
for script in "$root"/scripts/*.sh; do
    bash -n "$script"
done
for script in "$root"/scripts/*.py; do
    python3 -B -c "import pathlib, sys; compile(pathlib.Path(sys.argv[1]).read_text(encoding='utf-8'), sys.argv[1], 'exec')" "$script"
done
pass "all shell and Python scripts parse cleanly"

leak_probe="$tmp/leak-probe.bin"
printf 'prefix\0%s/secret\0%s\n' "$HOME" "$(printf '%0*d' 100000 0)" > "$leak_probe"
if (assert_no_string_leak "$leak_probe" "$HOME" "HOME") >/dev/null 2>&1; then
    fail "assert_no_string_leak failed to detect embedded HOME path"
fi
pass "binary string leak detector catches embedded HOME without SIGPIPE false-pass"

init_git_repo() {
    local dir="$1"
    git -C "$dir" init -q
    git -C "$dir" config user.name "ETRA Packaging Test"
    git -C "$dir" config user.email "packaging-test@example.invalid"
    git -C "$dir" add -A
    git -C "$dir" commit -q -m "Packaging test snapshot"
}

copy_workspace() {
    local dest="$1"
    mkdir -p "$dest"
    python3 -B - "$root" "$dest" <<'PY'
import pathlib
import shutil
import sys

src_root = pathlib.Path(sys.argv[1])
dst_root = pathlib.Path(sys.argv[2])
entries = [
    "Cargo.toml", "Cargo.lock", "LICENSE", "README.md", "ruff.toml",
    "docs", "examples", "src", "tests", "service",
    "agents", "worker", "mac", "qualification", "integrations", "migration", "scripts",
]
ignore = shutil.ignore_patterns(
    ".git", ".DS_Store", "._*", "__pycache__", "*.pyc", "*.pyo",
    ".venv", ".ruff_cache", ".pytest_cache", "target", ".build", "build", "dist",
    ".env*", ".cache", ".t3", ".codex", "node_modules", "*.sqlite*", "*.db*", "*.log",
)
for name in entries:
    src = src_root / name
    if not src.exists():
        sys.exit(f"Missing required workspace path: {name}")
    dst = dst_root / name
    if src.is_dir():
        shutil.copytree(src, dst, ignore=ignore, symlinks=True)
    else:
        shutil.copy2(src, dst)
PY
}

# 1. Missing required component must fail fast.
for missing in agents worker mac qualification docs/specification integrations/t3/bridge/etra-t3 \
    integrations/t3/fork/README.md integrations/t3/fork/etra-fork integrations/t3/fork/test_fork.py \
    integrations/t3/fork/etra-update integrations/t3/fork/start integrations/t3/fork/test_update.py \
    integrations/t3/isolation/etra-isolate integrations/t3/setup/etra-t3-start \
    integrations/t3/live/test_live.py \
    migration/AGENT.md qualification/native/run.py; do
    label=${missing//\//-}
    repo="$tmp/missing-$label"
    copy_workspace "$repo"
    rm -rf "$repo/$missing"
    init_git_repo "$repo"
    if (cd "$repo" && CARGO_HOME="$tmp/empty" CARGO_NET_OFFLINE=true bash scripts/package.sh "$tmp/out") >"$tmp/missing.log" 2>&1; then
        fail "package.sh should fail when $missing is missing"
    fi
    grep -Fq "$missing" "$tmp/missing.log" || \
        fail "package.sh error did not mention missing $missing: $(cat "$tmp/missing.log")"
    pass "package.sh fails fast when $missing is missing"
done

# 2. Version mismatch between etra and etrad must fail fast.
repo="$tmp/mismatch"
copy_workspace "$repo"
for file in "$repo/service/Cargo.toml" "$repo/service/Cargo.lock"; do
    sed '/^name = "etrad"$/ {n;s/^version = .*/version = "99.0.0"/;}' "$file" > "$file.new"
    mv "$file.new" "$file"
done
init_git_repo "$repo"
if (cd "$repo" && bash scripts/package.sh "$tmp/out-mismatch") >"$tmp/mismatch.log" 2>&1; then
    fail "package.sh should fail on version mismatch between etra and etrad"
fi
grep -Fq 'Package version mismatch:' "$tmp/mismatch.log" || \
    fail "package.sh error did not report version mismatch: $(cat "$tmp/mismatch.log")"
pass "package.sh fails fast on etra/etrad version mismatch"

# 3. Full end-to-end package + check-archive verification of the actual package.
repo="$tmp/full"
copy_workspace "$repo"
init_git_repo "$repo"
printf 'uncommitted edit\n' > "$repo/integrations/t3/bridge/etra-t3"
touch "$repo/migration/owner.sqlite"
out="$tmp/dist"
pkg_tmp="$tmp/pkg-tmp"
mkdir -p "$pkg_tmp"
(cd "$repo" && TMPDIR="$pkg_tmp" bash scripts/package.sh "$out")
version=$(cargo metadata --no-deps --format-version 1 --locked --manifest-path "$repo/Cargo.toml" | jq -er '.packages[] | select(.name == "etra") | .version')
name="etra-$version-$(uname -s)-$(uname -m)"
archive="$out/$name.tar.gz"
test -f "$archive" || fail "Expected archive not produced: $archive"
pass "package.sh built $name.tar.gz"

# Check that the offline suite ignores a configured T3 fork. Keep TMPDIR=/tmp
# to prove macOS otool -L skips the executable header path.
(cd "$repo" && TMPDIR=/tmp ETRA_T3_TEST_FORK="$tmp/absent" bash scripts/check-archive.sh "$out") \
    2>&1 | tee "$tmp/archive.log"
for suite in test_etra_t3 test_fork test_migration test_native; do
    grep -Fq "($suite." "$tmp/archive.log" || fail "Installed check skipped $suite"
done
pass "check-archive.sh verified $name.tar.gz end-to-end (including TMPDIR=/tmp)"

# Verify built binaries do not embed builder HOME or package scratch paths.
inspect="$tmp/inspect"
mkdir -p "$inspect"
tar -xzf "$archive" -C "$inspect"
for bin in "$inspect/$name/etra" "$inspect/$name/etrad"; do
    assert_no_string_leak "$bin" "$HOME" "HOME"
    assert_no_string_leak "$bin" "$tmp" "scratch"
done
if [ "$(uname -s)" = "Darwin" ]; then
    app_exec=$(plutil -convert json -o - "$inspect/$name/ETRA.app/Contents/Info.plist" | jq -er '.CFBundleExecutable')
    assert_no_string_leak "$inspect/$name/ETRA.app/Contents/MacOS/$app_exec" "$HOME" "HOME"
    assert_no_string_leak "$inspect/$name/ETRA.app/Contents/MacOS/$app_exec" "$tmp" "scratch"
fi
for req in service/docs service/examples agents worker mac; do
    test -d "$inspect/$name/$req" || fail "Archive missing required directory $req"
done
trees=(integrations/t3 migration qualification/native docs/specification)
mkdir "$tmp/expected"
git -C "$repo" archive HEAD "${trees[@]}" | tar -xf - -C "$tmp/expected"
for tree in "${trees[@]}"; do
    diff -ru "$tmp/expected/$tree" "$inspect/$name/$tree"
done
for tool in integrations/t3/bridge/etra-t3 integrations/t3/fork/etra-fork \
    integrations/t3/isolation/etra-isolate integrations/t3/setup/etra-t3-start \
    migration/etra-migrate qualification/native/run.py; do
    test -x "$inspect/$name/$tool" || fail "Archive missing executable $tool"
done
pass "Archive binaries and source tree are free of builder paths and scratch artifacts"

# 4. Negative tests: tampered archives must be rejected by check-archive.sh.
repack() {
    local src_dir="$1"
    local dest_tar="$2"
    (
        cd "$src_dir"
        tar -czf "$dest_tar" "$name"
    )
}

run_tamper_case() {
    local label="$1"
    shift
    local work="$tmp/tamper-$label"
    mkdir -p "$work/extract" "$work/dist"
    tar -xzf "$archive" -C "$work/extract"
    "$@" "$work/extract/$name"
    repack "$work/extract" "$work/dist/$name.tar.gz"
    if (cd "$repo" && bash scripts/check-archive.sh "$work/dist") >"$work/check.log" 2>&1; then
        fail "check-archive.sh should have rejected tampered archive ($label)"
    fi
    pass "check-archive.sh rejected tampered archive ($label)"
}

tamper_ds_store() { touch "$1/.DS_Store"; }
tamper_missing_etrad() { rm -f "$1/etrad"; }
tamper_missing_rusqlite_notice() { rm -rf "$1"/THIRD_PARTY/rusqlite-*; }
tamper_dev_path() { printf '\n/Users/devuser/private/project\n' >> "$1/README.md"; }
tamper_missing_qualification() { rm -rf "$1/qualification"; }
tamper_bridge_mode() { chmod -x "$1/integrations/t3/bridge/etra-t3"; }
tamper_fork_mode() { chmod -x "$1/integrations/t3/fork/etra-fork"; }
tamper_native_mode() { chmod -x "$1/qualification/native/run.py"; }
tamper_migration_guide() { rm "$1/migration/AGENT.md"; }
tamper_registry() { touch "$1/integrations/t3/registry.sqlite-wal"; }
tamper_cache() { mkdir "$1/migration/__pycache__"; }

run_tamper_case "ds_store" tamper_ds_store
run_tamper_case "missing_etrad" tamper_missing_etrad
run_tamper_case "missing_rusqlite_notice" tamper_missing_rusqlite_notice
run_tamper_case "dev_path" tamper_dev_path
run_tamper_case "missing_qualification" tamper_missing_qualification
run_tamper_case "bridge_mode" tamper_bridge_mode
run_tamper_case "fork_mode" tamper_fork_mode
run_tamper_case "native_mode" tamper_native_mode
run_tamper_case "migration_guide" tamper_migration_guide
run_tamper_case "registry" tamper_registry
run_tamper_case "cache" tamper_cache

if [ "$(uname -s)" = "Darwin" ]; then
    tamper_missing_app() { rm -rf "$1/ETRA.app"; }
    tamper_app_etrad() {
        printf 'corrupted' >> "$1/ETRA.app/Contents/MacOS/etrad"
    }
    tamper_misplaced_app_etrad() {
        mv "$1/ETRA.app/Contents/MacOS/etrad" "$1/ETRA.app/Contents/Resources/etrad"
        codesign --force --sign - "$1/ETRA.app" >/dev/null 2>&1
    }
    tamper_app_version() {
        plutil -replace CFBundleShortVersionString -string "0.1.0" "$1/ETRA.app/Contents/Info.plist"
        codesign --force --sign - "$1/ETRA.app" >/dev/null 2>&1
    }
    run_tamper_case "missing_app" tamper_missing_app
    run_tamper_case "mismatched_app_etrad" tamper_app_etrad
    run_tamper_case "misplaced_app_etrad" tamper_misplaced_app_etrad
    run_tamper_case "mismatched_app_version" tamper_app_version
fi

echo "All packaging contract tests passed."
