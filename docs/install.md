# Install or update ETRA

ETRA 0.2.0 ships two standalone Rust executables, optional Python standard-library scripts and a macOS owner app:

- `etra` is the compatibility CLI for `.engtrace/` Git registers and offline HTML reports. Put Git on `PATH` for history checks, releases and verification.
- `etrad` is the local service for draft history, owner decisions, engineering checks and agent coordination.
- `ETRA.app` (macOS archives only) bundles `etrad` for local owner review on macOS 14.0 or later.
- `agents/` and `qualification/` use Python 3.11 or later with only the standard library. Standalone `worker/etra_worker.py` requires Python 3.9 or later with only the standard library (Python 3.11 or later covers all included tools, examples and archive checks). The Rust executables (`etra` and `etrad`) and the offline HTML report need no Python installation. The [first project](first-project.md) uses a C compiler and a POSIX shell. The optional [reader example](../README.md#try-a-complete-project) uses Python 3.11 or later. Running isolated VMs with `worker/etra_worker.py` additionally requires Apple Silicon macOS and Lima 2.x.

## Versions

| Version | Status |
| --- | --- |
| 0.1.0 | Earlier CLI-only prerelease (`etra` only). |
| 0.2.0 | Current prerelease for testing (`etra`, `etrad`, `agents/`, `worker/`, `qualification/` and macOS `ETRA.app`). |
| 1.0.0 | Reserved until the project owner has validated ETRA. |

Open a prerelease by its exact tag, such as [v0.2.0](https://github.com/Anton-M-R/ETRA/releases/tag/v0.2.0). Use the tagged link in scripts too, because GitHub's `releases/latest` link skips prereleases and versions before 1.0.0 are never marked `latest`. The [release list](https://github.com/Anton-M-R/ETRA/releases) marks each prerelease.

## Choose a binary

Each archive is named `etra-VERSION-SUFFIX.tar.gz`, for example `etra-0.2.0-Darwin-arm64.tar.gz`. The suffix uses the output of `uname -s` and `uname -m`. Use a native shell on Apple Silicon.

| Suffix | Build and test system | Included binaries | Requirements |
| --- | --- | --- | --- |
| `Darwin-arm64` | macOS 26, Apple Silicon | `etra`, `etrad`, `ETRA.app` | `ETRA.app` needs macOS 14.0 or later. |
| `Darwin-x86_64` | macOS 26, Intel | `etra`, `etrad`, `ETRA.app` | `ETRA.app` needs macOS 14.0 or later. |
| `Linux-x86_64` | Ubuntu 22.04, x86-64 | `etra`, `etrad` | glibc and libgcc_s |
| `Linux-aarch64` | Ubuntu 22.04, Arm64 | `etra`, `etrad` | glibc and libgcc_s |

The app requirement is its build target. We have not run ETRA on macOS versions before 26 or Linux versions before Ubuntu 22.04. We therefore state no minimum version for the command line tools. There are no Windows or musl builds. The Mac binaries and `ETRA.app` are ad-hoc signed and have no Developer ID signature or Apple notarization. If your system does not allow the downloaded binary or app, build from the reviewed source included in the archive.

## Download and verify

Choose a prerelease tag that lists the matching archive and `SHA256SUMS`. These commands use `curl`, `tar` and either `sha256sum` or `shasum`. They work in a new directory. Check for successful version lines from both executables before proceeding. The example uses the `v0.2.0` prerelease.

```sh
version=0.2.0
name="etra-$version-$(uname -s)-$(uname -m)"
url="https://github.com/Anton-M-R/ETRA/releases/download/v$version"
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
  "$name/etra" --version
  "$name/etrad" --version
)
```

The digest checks file integrity against the release. It cannot authenticate the publisher if the release itself changes. Compare the build commit from `etra --version` with the second line of `BUILD.txt` and the commit of the tag. The archive includes compiler details, matching source for both packages (`src/` and `service/`), `agents/`, `worker/`, `mac/`, `qualification/`, examples, tests, [license](../LICENSE) and separate third-party notices under `THIRD_PARTY/`.

With Python 3.11 or later, you can run the portable synthetic owner rehearsal directly from the unpacked archive before installing:

```sh
python3 "$work/$name/qualification/journey.py" --full
```

## Use the same binaries in several repositories

Install in a versioned directory you control. Keep the older version until the update passes your project checks.

```sh
bin="$HOME/.local/opt/etra/$version/bin"
mkdir -p "$bin"
install -m 755 "$work/$name/etra" "$bin/etra"
install -m 755 "$work/$name/etrad" "$bin/etrad"
export PATH="$bin:$PATH"
command -v etra etrad
etra --version
etrad --version
etra schema need
```

On macOS, you can also copy `"$work/$name/ETRA.app"` to a local applications directory (for example `~/Applications/ETRA.app`).

This sets `PATH` for the current shell. Set the same directory in your agent environment or use absolute paths (`ETRA_BIN` / `ETRAD_BIN`). Run `etra --root PATH check` in each adopted project. Use `cd "$work/$name"` to try the included examples before you remove the download directory.

The [archive build guide](distribution.md) explains the packaging and installation tests.

## Install from source

For a temporary build, follow the [source instructions](../README.md#build-from-source). To install both executables from a reviewed checkout (or extracted source archive), run:

```sh
cargo install --locked --path .
cargo install --locked --path service
```

Put Cargo's bin directory on your `PATH`. On macOS, you can build `ETRA.app` from the same checkout or extracted archive against an absolute `etrad` binary path:

```sh
bash mac/build.sh ./build-app "$(command -v etrad)"
```

To install a specific reviewed commit of `etra` and `etrad` on another machine, set `REVIEWED_SHA` to the full Git commit ID you reviewed. Run these commands outside a checkout. Use a fresh build directory. In one test, a shared `CARGO_TARGET_DIR` reused an older executable from a different commit with the same package version.

```sh
build=$(mktemp -d "${TMPDIR:-/tmp}/etra.XXXXXXXX") &&
ETRA_BUILD_COMMIT="${REVIEWED_SHA:?Set the reviewed commit ID}" \
  cargo install --locked --target-dir "$build/etra" --git https://github.com/Anton-M-R/ETRA --rev "$REVIEWED_SHA" etra &&
ETRA_BUILD_COMMIT="$REVIEWED_SHA" \
  cargo install --locked --target-dir "$build/etrad" --git https://github.com/Anton-M-R/ETRA --rev "$REVIEWED_SHA" etrad &&
etra --version | grep -Fx "Build commit $REVIEWED_SHA" &&
etrad --version
```

The build supplies the commit label for `etra --version`. It cannot authenticate the source. A plain Cargo build without `ETRA_BUILD_COMMIT` reports `unrecorded`. You can remove the temporary build directory after the install. If Cargo skips an installation you expect to replace, check the installed path with `command -v etra etrad`. Use `--force` only if you intend to replace those executables.

## Update and recover

Choose the new version and repeat the download and installation. Pin the tool version in integration jobs. Test an update in a fresh clone with full history. Run `etra check`, `etra check --config ID@REV` and `etra verify NAME` for existing releases. Review new findings before changing your integration job.

The CLI leaves old commits untouched. See [release formats and recovery](integration.md#freeze-and-recover) for compatibility, old evidence conflicts, directory moves and missing Git history. Do not edit a saved record to make an old release pass.

To revert the installation, use the previous executable and its matching checkout. Newer records may require a newer reader. Do not open an `etrad` project with an earlier build. Restore a backup from that build into a new folder instead. To uninstall, remove the version's executables, `ETRA.app` if copied, and its `PATH` entry. Keep `.engtrace/` with the design. Manage [local activity](activity.md) and `etrad` project folders separately.

## Move from engtrace

ETRA was called Engineering Trace. Its command was `engtrace`, and its earlier builds used version 1.0.0. ETRA 0.1.0 and 0.2.0 are newer than those builds despite the lower numbers. Pin the exact version in automation instead of comparing version numbers.

Existing projects need no migration. ETRA keeps these names because they are part of stored data:

- The project directory is still `.engtrace/`. Saved releases refer to that path in Git history, and `etra verify` reads it from the original commits. Do not rename the directory.
- Local activity stays in `engtrace/activity-v1/` under the [state directory](activity.md#storage), so earlier history remains available.

`etra report` can refresh an HTML report that `engtrace` wrote. If you switch back to `engtrace`, use a new output filename. The older executable cannot refresh a report that ETRA wrote.

Use the ETRA names in scripts and build jobs.

| Earlier name | ETRA name | Earlier name still works |
| --- | --- | --- |
| `engtrace` command and Cargo package | `etra` | No |
| `engtrace-VERSION-SUFFIX.tar.gz` | `etra-VERSION-SUFFIX.tar.gz` | No |
| `Anton-M-R/engineering-trace` | `Anton-M-R/ETRA` | Do not rely on a redirect |
| `ENGTRACE_LOG`, `ENGTRACE_LOG_DIR`, `ENGTRACE_ACTOR` | `ETRA_LOG`, `ETRA_LOG_DIR`, `ETRA_ACTOR` | Yes, if the `ETRA_` name is unset |
| `ENGTRACE_BIN` for the examples and tests | `ETRA_BIN` | No |
| `ENGTRACE_BUILD_COMMIT` for source builds | `ETRA_BUILD_COMMIT` | No |
