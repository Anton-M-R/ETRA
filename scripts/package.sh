#!/usr/bin/env bash
# Package the committed source, etra CLI, etrad service and (on macOS) ETRA.app.
# Run from the repository root.
set -euo pipefail
export LC_ALL=C TZ=UTC COPYFILE_DISABLE=1
umask 022

mkdir -p "${1:?Supply the output directory}"
out=$(cd "$1" && pwd -P)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
tmp=$(cd "$tmp" && pwd -P)

commit=$(git rev-parse --verify HEAD)
stamp=$(git show -s --date=format-local:%Y%m%d%H%M.%S --format=%cd "$commit")
host=$(rustc -vV | awk '/^host:/ {print $2}')

assert_no_binary_path_leak() {
    local bin="$1"
    local needle="$2"
    local label="$3"
    [ -n "$needle" ] || return 0
    local hits
    hits=$(strings "$bin" | grep -F -- "$needle" || true)
    if [ -n "$hits" ]; then
        echo "Binary $bin leaks $label path" >&2
        exit 1
    fi
}

# Fail fast if any required release component is absent from HEAD.
required_trees=(
    Cargo.toml Cargo.lock LICENSE README.md docs examples src tests ruff.toml
    service agents worker mac qualification
)
required_paths=(
    service/Cargo.toml service/Cargo.lock service/docs service/examples service/src service/tests
    mac/build.sh
    qualification/journey.py
)
for path in "${required_trees[@]}" "${required_paths[@]}"; do
    if ! git cat-file -e "$commit:$path" 2>/dev/null; then
        echo "Missing required committed path in HEAD: $path" >&2
        exit 1
    fi
done

# Exclude uncommitted changes, local Cargo settings and build outputs.
mkdir "$tmp/source"
git archive "$commit" "${required_trees[@]}" | tar -xf - -C "$tmp/source"
cd "$tmp/source"

# Verify both Rust packages declare the same locked version before compiling.
cargo metadata --format-version 1 --locked --filter-platform "$host" > "$tmp/meta-etra"
cargo metadata --manifest-path service/Cargo.toml --format-version 1 --locked --filter-platform "$host" > "$tmp/meta-etrad"
version=$(jq -er '.packages[] | select(.name == "etra") | .version' "$tmp/meta-etra")
service_version=$(jq -er '.packages[] | select(.name == "etrad") | .version' "$tmp/meta-etrad")
if [ "$version" != "$service_version" ]; then
    echo "Package version mismatch: etra=$version etrad=$service_version" >&2
    exit 1
fi

cargo_home="${CARGO_HOME:-$HOME/.cargo}"
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$tmp=/build"$'\x1f'"--remap-path-prefix=$cargo_home=/cargo"$'\x1f'"--remap-path-prefix=$HOME=/builder"$'\x1f'"-C"$'\x1f'"strip=symbols"
export CFLAGS="-ffile-prefix-map=$tmp=/build -ffile-prefix-map=$cargo_home=/cargo -ffile-prefix-map=$HOME=/builder ${CFLAGS:-}"

CARGO_TARGET_DIR="$tmp/target-etra" ETRA_BUILD_COMMIT="$commit" \
    cargo build --release --locked --target "$host"
cp "$tmp/target-etra/$host/release/etra" .

CARGO_TARGET_DIR="$tmp/target-etrad" ETRA_BUILD_COMMIT="$commit" \
    cargo build --release --locked --manifest-path service/Cargo.toml --target "$host"
cp "$tmp/target-etrad/$host/release/etrad" .

name="etra-$version-$(uname -s)-$(uname -m)"
./etra --version | grep -Fx "etra $version"
./etra --version | grep -Fx "Build commit $commit"
./etrad --version | grep -Fx "etrad $version"

assert_no_binary_path_leak "$tmp/source/etra" "$HOME" "HOME"
assert_no_binary_path_leak "$tmp/source/etra" "$tmp" "build"
assert_no_binary_path_leak "$tmp/source/etrad" "$HOME" "HOME"
assert_no_binary_path_leak "$tmp/source/etrad" "$tmp" "build"

if [ "$(uname -s)" = "Darwin" ]; then
    # Ad-hoc sign both standalone executables before copying etrad into ETRA.app
    # so Intel builds have signed standalone binaries and a signed nested helper.
    codesign --force --sign - "$tmp/source/etra"
    codesign --force --sign - "$tmp/source/etrad"
    codesign --verify --strict "$tmp/source/etra"
    codesign --verify --strict "$tmp/source/etrad"

    # Build ETRA.app from a scratch copy so mac/ in the archive stays pristine.
    cp -R "$tmp/source" "$tmp/mac-work"
    (
        cd "$tmp/mac-work"
        ETRA_VERSION="$version" ETRA_BUILD_COMMIT="$commit" \
            bash mac/build.sh "$tmp/source" "$tmp/source/etrad"
    )
    test -d "$tmp/source/ETRA.app"
    plist="$tmp/source/ETRA.app/Contents/Info.plist"
    plutil -lint "$plist" >/dev/null
    app_version=$(plutil -convert json -o - "$plist" | jq -er '.CFBundleShortVersionString')
    if [ "$app_version" != "$version" ]; then
        echo "ETRA.app CFBundleShortVersionString ($app_version) does not match package version ($version)" >&2
        exit 1
    fi
    app_commit=$(plutil -convert json -o - "$plist" | jq -er '.ETRABuildCommit')
    if [ "$app_commit" != "$commit" ]; then
        echo "ETRA.app ETRABuildCommit ($app_commit) does not match commit ($commit)" >&2
        exit 1
    fi
    app_exec=$(plutil -convert json -o - "$plist" | jq -er '.CFBundleExecutable')
    test -x "$tmp/source/ETRA.app/Contents/MacOS/$app_exec"
    bundled_etrad="$tmp/source/ETRA.app/Contents/MacOS/etrad"
    test -x "$bundled_etrad" || { echo "ETRA.app is missing executable Contents/MacOS/etrad" >&2; exit 1; }
    cmp "$tmp/source/etrad" "$bundled_etrad"
    codesign --verify --deep --strict "$tmp/source/ETRA.app"
    assert_no_binary_path_leak "$tmp/source/ETRA.app/Contents/MacOS/$app_exec" "$HOME" "HOME"
    assert_no_binary_path_leak "$tmp/source/ETRA.app/Contents/MacOS/$app_exec" "$tmp" "build"
fi

{
    printf '%s\n%s\n%s\n' "$name" "$commit" "$(rustc -vV)"
    if [ "$(uname -s)" = "Darwin" ]; then
        swift --version 2>&1
    fi
} > BUILD.txt

if grep -Fq "$HOME" BUILD.txt || grep -Fq "$tmp" BUILD.txt; then
    echo "BUILD.txt contains local builder paths" >&2
    exit 1
fi

# Include notices for the actual dependency tree of both packages, including build tools.
mkdir THIRD_PARTY
cp "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" THIRD_PARTY/RUST-COPYRIGHT-library.html
{
    cargo tree --locked --target "$host" -e normal,build --prefix none --no-dedupe |
        awk 'NF >= 2 && $2 ~ /^v/ && $1 != "etra" {print $1 "-" substr($2,2)}'
    cargo tree --manifest-path service/Cargo.toml --locked --target "$host" -e normal,build --prefix none --no-dedupe |
        awk 'NF >= 2 && $2 ~ /^v/ && $1 != "etrad" {print $1 "-" substr($2,2)}'
} | sort -u > "$tmp/used"
{
    jq -r '.packages[] | [.name+"-"+.version, .manifest_path] | @tsv' "$tmp/meta-etra"
    jq -r '.packages[] | [.name+"-"+.version, .manifest_path] | @tsv' "$tmp/meta-etrad"
} | sort -u > "$tmp/paths"
while IFS=$'\t' read -r crate manifest; do
    grep -Fxq "$crate" "$tmp/used" || continue
    dir=$(dirname "$manifest")
    mkdir -p "THIRD_PARTY/$crate"
    for file in "$dir"/{LICENSE,LICENCE,COPYING,COPYRIGHT,NOTICE,UNLICENSE}*; do
        if test -f "$file"; then cp "$file" "THIRD_PARTY/$crate/"; fi
    done
    test -n "$(ls "THIRD_PARTY/$crate")" || { echo "Missing notices for $crate" >&2; exit 1; }
    echo "$crate"
done < "$tmp/paths" | sort -u > "$tmp/copied"
diff -u "$tmp/used" "$tmp/copied"

# Normalize archive metadata. Keep host names and account details out.
cd "$tmp"
mv source "$name"
find "$name" -exec touch -h -t "$stamp" {} +
if tar --version | grep bsdtar >/dev/null; then
    owner=(--uid 0 --gid 0 --uname root --gname root)
else
    owner=(--owner=0 --group=0 --numeric-owner)
fi
find "$name" -print | sort |
    tar -cf - --format=ustar "${owner[@]}" --no-recursion -T - |
    gzip -n > "$tmp/package.tar.gz"
mv "$tmp/package.tar.gz" "$out/$name.tar.gz"
echo "$out/$name.tar.gz"
