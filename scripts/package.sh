#!/usr/bin/env bash
# Package the committed source and its native executable. Run from the repository root.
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

# Exclude uncommitted changes, local Cargo settings and build outputs.
mkdir "$tmp/source"
git archive "$commit" Cargo.toml Cargo.lock LICENSE README.md docs examples src tests ruff.toml |
    tar -xf - -C "$tmp/source"
cd "$tmp/source"
export CARGO_TARGET_DIR="$tmp/target"
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$tmp=/build"$'\x1f'"--remap-path-prefix=$HOME=/builder"
ENGTRACE_BUILD_COMMIT="$commit" cargo build --release --locked --target "$host"
cp "$CARGO_TARGET_DIR/$host/release/engtrace" .
cargo metadata --format-version 1 --locked --filter-platform "$host" > "$tmp/meta"
version=$(jq -er '.packages[] | select(.name == "engtrace") | .version' "$tmp/meta")
name="engtrace-$version-$(uname -s)-$(uname -m)"
./engtrace --version | grep -Fx "engtrace $version"
./engtrace --version | grep -Fx "Build commit $commit"
printf '%s\n%s\n%s\n' "$name" "$commit" "$(rustc -vV)" > BUILD.txt

# Include notices for the actual dependency tree, including build tools.
mkdir THIRD_PARTY
cp "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" THIRD_PARTY/RUST-COPYRIGHT-library.html
cargo tree --locked --target "$host" -e normal,build --prefix none --no-dedupe |
    awk '$1 != "engtrace" {print $1 "-" substr($2,2)}' | sort -u > "$tmp/used"
jq -r '.packages[] | [.name+"-"+.version, .manifest_path] | @tsv' "$tmp/meta" > "$tmp/paths"
while IFS=$'\t' read -r crate manifest; do
    grep -Fxq "$crate" "$tmp/used" || continue
    dir=$(dirname "$manifest")
    mkdir "THIRD_PARTY/$crate"
    for file in "$dir"/{LICENSE,LICENCE,COPYING,COPYRIGHT,NOTICE,UNLICENSE}*; do
        if test -f "$file"; then cp "$file" "THIRD_PARTY/$crate/"; fi
    done
    test -n "$(ls "THIRD_PARTY/$crate")" || { echo "Missing notices for $crate" >&2; exit 1; }
    echo "$crate"
done < "$tmp/paths" | sort > "$tmp/copied"
diff -u "$tmp/used" "$tmp/copied"

# Normalize archive metadata. Keep host names and account details out.
cd "$tmp"
mv source "$name"
find "$name" -exec touch -t "$stamp" {} +
if tar --version | grep -q bsdtar; then
    owner=(--uid 0 --gid 0 --uname root --gname root)
else
    owner=(--owner=0 --group=0 --numeric-owner)
fi
find "$name" -print | sort |
    tar -cf - --format=ustar "${owner[@]}" --no-recursion -T - |
    gzip -n > "$tmp/package.tar.gz"
mv "$tmp/package.tar.gz" "$out/$name.tar.gz"
echo "$out/$name.tar.gz"
