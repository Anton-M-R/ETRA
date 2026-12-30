# Install or update Engineering Trace

The executable is `engtrace`. Put Git on PATH for history checks, releases and verification. The Rust executable and the offline report need no Python installation. The [first project](first-project.md) also uses a C compiler and a POSIX shell. The optional [reader example](../README.md#try-a-complete-project) uses Python 3.11 or later.

## Choose a binary

Use the [versioned releases](https://github.com/Anton-M-R/engineering-trace/releases). The name uses the output of `uname -s` and `uname -m`. Use a native shell on Apple Silicon.

| Suffix | Build and test system | Binary requirements |
| --- | --- | --- |
| `Darwin-arm64` | macOS 26, Apple Silicon | macOS 11 deployment target |
| `Darwin-x86_64` | macOS 26, Intel | macOS 10.12 deployment target |
| `Linux-x86_64` | Ubuntu 22.04, x86-64 | glibc 2.34 and libgcc_s |
| `Linux-aarch64` | Ubuntu 22.04, Arm64 | glibc 2.34 and libgcc_s |

The requirements come from the binary headers and imported symbols. Tests ran on the systems in the middle column. Earlier OS versions remain unverified. There are no Windows or musl builds. The Mac archives have no Developer ID signature or Apple notarization. If your system does not allow the downloaded binary, build from the reviewed source.

## Download and verify

Choose a release that lists the matching archive and `SHA256SUMS`. These commands use curl, tar and either sha256sum or shasum. They work in a new directory. Check for a successful version line before proceeding. The example uses v1.0.0.

```sh
version=1.0.0
name="engtrace-$version-$(uname -s)-$(uname -m)"
url="https://github.com/Anton-M-R/engineering-trace/releases/download/v$version"
work=$(mktemp -d)
(
  set -eu
  cd "$work"
  curl -fLsS -O "$url/$name.tar.gz"
  curl -fLsS -O "$url/SHA256SUMS"
  if command -v sha256sum >/dev/null; then
    sha256sum "$name.tar.gz"
  else
    shasum -a 256 "$name.tar.gz"
  fi | grep -Fx -f - SHA256SUMS
  tar -xzf "$name.tar.gz"
  "$name/engtrace" --version
)
```

The digest checks file integrity against the release. It cannot authenticate the publisher if the release itself changes. Compare the build commit from `engtrace --version` with the second line of `BUILD.txt` and the commit of the tag. The version also shows which release format this executable writes. The archive includes the compiler details, matching source, examples, tests, [license](../LICENSE) and separate third-party notices.

## Use the same binary in several repositories

Install in a versioned directory you control. Keep the older version until the update passes your project checks.

```sh
bin="$HOME/.local/opt/engtrace/$version/bin"
mkdir -p "$bin"
install -m 755 "$work/$name/engtrace" "$bin/engtrace"
export PATH="$bin:$PATH"
command -v engtrace
engtrace --version
engtrace schema need
```

This sets PATH for the current shell. Set the same directory in your agent environment or use the absolute path. Run `engtrace --root PATH check` in each adopted project. Use `cd "$work/$name"` to try the included examples before you remove the download directory.

The [archive build guide](distribution.md) explains the packaging and installation tests.

## Install from source

For a temporary build, follow the [source instructions](../README.md#build-from-source). To install the CLI from a reviewed checkout, run `cargo install --locked --path .` at its root. Put Cargo's bin directory on your `PATH`.

To install the same revision on another machine, set `REVIEWED_SHA` to the full Git commit ID you reviewed. Run these commands outside a checkout. Use a fresh build directory. In one test, a shared `CARGO_TARGET_DIR` reused an older executable from a different commit with the same package version.

```sh
build=$(mktemp -d "${TMPDIR:-/tmp}/engtrace.XXXXXXXX") &&
ENGTRACE_BUILD_COMMIT="${REVIEWED_SHA:?Set the reviewed commit ID}" \
  cargo install --locked --target-dir "$build" --git https://github.com/Anton-M-R/engineering-trace --rev "$REVIEWED_SHA" engtrace &&
engtrace --version | grep -Fx "Build commit $REVIEWED_SHA"
```

The last command checks the executable on `PATH` against the requested commit label. The build supplies the label. It cannot authenticate the source. A plain Cargo build without `ENGTRACE_BUILD_COMMIT` reports `unrecorded`. You can remove the temporary build directory after the install. If Cargo skips an installation you expect to replace, check the installed path with `command -v engtrace`. Use `--force` only if you intend to replace that executable.

## Update and recover

Choose the new version and repeat the download and installation. Pin the tool version in integration jobs. Test an update in a fresh clone with full history. Run `engtrace check`, `engtrace check --config ID@REV` and `engtrace verify NAME` for existing releases. Review new findings before changing your integration job.

The CLI leaves old commits untouched. See [release formats and recovery](integration.md#freeze-and-recover) for compatibility, old evidence conflicts, directory moves and missing Git history. Do not edit a saved record to make an old release pass.

To revert the installation, use the previous executable and its matching checkout. Newer records may require a newer reader. To uninstall, remove the version's executable and its PATH entry. Keep `.engtrace/` with the design. Manage [local activity](activity.md) separately.
