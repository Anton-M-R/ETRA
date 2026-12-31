# Install or update ETRA

For the 0.3.1 prerelease, start with the [source build](../README.md#build-from-source) or a [verified archive](#download-and-verify) for the exact revision under test. Use a disposable project. Keep the release directory intact if you want to use T3 or migration.

- `etra` is the compatibility CLI for `.engtrace/` Git registers and offline HTML reports. Put Git on `PATH` for history checks, releases and verification.
- `etrad` is the local service for draft history, owner decisions, engineering checks and agent coordination.
- `ETRA.app` (macOS archives only) bundles `etrad` for local owner review on macOS 14.0 or later.
- The Rust executables and offline HTML report need no Python. Use Python 3.11 or later for [migration](../migration/README.md), the agent host, examples and qualification. The [first project](first-project.md) uses a C compiler and a POSIX shell. The optional [Linux VM worker](../worker/README.md) needs Apple silicon, macOS and Lima 2.x.
- [Managed T3](#managed-t3-on-macos) needs a separate build. Choose Workbench for your usual providers or the web client for the offline trial.

## Versions

| Version | Status |
| --- | --- |
| 0.1.0 | Earlier CLI-only prerelease (`etra` only). |
| 0.2.0 | Published prerelease with the Git CLI, local service, agent and VM tools, rehearsal and Mac app. |
| 0.3.0 | Added assisted migration, the local T3 trial, project briefs, native jobs and workshop and build review. See the [recorded runs](specification/verification.md#prerelease). |
| 0.3.1 | Adds the helper for a local Workbench build with normal T3 providers. See the [milestones and open checks](specification/roadmap.md#milestones). |
| 1.0.0 | Reserved until the project owner has validated ETRA. |

Open a prerelease by its exact tag, such as [v0.2.0](https://github.com/Anton-M-R/ETRA/releases/tag/v0.2.0). Use the tagged link in scripts too, because GitHub's `releases/latest` link skips prereleases and versions before 1.0.0 are never marked `latest`. The [release list](https://github.com/Anton-M-R/ETRA/releases) marks each prerelease.

## Choose a binary

Each archive is named `etra-VERSION-SUFFIX.tar.gz`. The suffix uses the output of `uname -s` and `uname -m`. Use a native shell on Apple silicon. The table lists the packaging targets. Check the release for available builds.

| Suffix | Build and test system | Included binaries | Requirements |
| --- | --- | --- | --- |
| `Darwin-arm64` | macOS 26, Apple Silicon | `etra`, `etrad`, `ETRA.app` | `ETRA.app` needs macOS 14.0 or later. |
| `Darwin-x86_64` | macOS 26, Intel | `etra`, `etrad`, `ETRA.app` | `ETRA.app` needs macOS 14.0 or later. |
| `Linux-x86_64` | Ubuntu 22.04, x86-64 | `etra`, `etrad` | glibc and libgcc_s |
| `Linux-aarch64` | Ubuntu 22.04, Arm64 | `etra`, `etrad` | glibc and libgcc_s |

The app requirement is its build target. We have not run ETRA on macOS versions before 26 or Linux versions before Ubuntu 22.04. We therefore state no minimum version for the command line tools. There are no Windows or musl builds. The Mac binaries and `ETRA.app` are ad-hoc signed and have no Developer ID signature or Apple notarization. If your system does not allow the downloaded binary or app, build from the reviewed source included in the archive.

## Download and verify

Choose a prerelease that lists the matching archive and `SHA256SUMS`. Use `0.3.1` for the [disposable project walkthrough](testing.md#disposable-project) only if both files are listed for that version. Otherwise [build this source](../README.md#build-from-source). For an earlier release, set `version` to its number. These commands use `curl`, `tar` and either `sha256sum` or `shasum`. Stop on any failure.

```sh
version=0.3.1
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

Check the version lines from both executables. Compare the build commit from `etra --version` with the second line of `BUILD.txt` and the commit of the tag. The digest checks file integrity against the release. It cannot authenticate the publisher if the release itself changes. The archive includes the matching source, examples, tests, [license](../LICENSE) and third-party notices. For 0.3.1, check that `migration/`, `integrations/t3/fork/etra-fork` and `qualification/native/` are present.

With Python 3.11 or later, run the portable owner rehearsal from the unpacked archive. Expect five synthetic cases and `OK`.

```sh
ETRAD_BIN="$work/$name/etrad" python3 "$work/$name/qualification/journey.py" --full
```

## Use the same binaries in several repositories

Keep the full verified tree in a fresh versioned directory. These commands continue in the download shell and refuse to reuse an installation. Keep the previous version until the update passes your project checks.

```sh
export ETRA_ROOT="$HOME/.local/opt/etra/$version"
mkdir -p "$(dirname "$ETRA_ROOT")" &&
mkdir "$ETRA_ROOT" &&
cp -R "$work/$name/." "$ETRA_ROOT/" &&
export PATH="$ETRA_ROOT:$PATH" &&
export ETRAD_BIN="$ETRA_ROOT/etrad"
command -v etra etrad
etra --version
etrad --version
etra schema need
```

On macOS, use `open "$ETRA_ROOT/ETRA.app"`. Check the [sample](../README.md#start-on-a-mac) before importing files.

This sets `PATH` for the current shell. Use `cd "$ETRA_ROOT"` for examples. In each existing Git register, run `etra --root PATH check` with the repository path. Keep the service, store and owner environment outside any agent shell.

The [archive build guide](distribution.md) explains the packaging and installation tests.

## Install from source

For the app, migration and T3, use the [source instructions](../README.md#build-from-source) and keep the source directory in place. Cargo alone installs only the executables. To install those from a reviewed checkout or extracted archive, run the following commands.

```sh
cargo install --locked --path .
cargo install --locked --path service
```

Put Cargo's bin directory on your `PATH`. On macOS, build `ETRA.app` from the same checkout or extracted archive with the absolute path of the matching `etrad`.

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

## Managed T3 on macOS

For normal providers, [build ETRA Workbench](../integrations/t3/fork/README.md) on Apple silicon from the `etra` branch of `Anton-M-R/t3code`. Its base is T3 Code v0.1.18. ETRA includes the [helper](../integrations/t3/fork/etra-fork). There is no public Workbench binary. Keep its profile separate from stock T3. Use your provider's normal sign-in on the host. Do not copy credentials or conversation databases. You do not need a local model.

For an offline trial, [install the patched web client](../integrations/t3/setup/README.md) in a different home. It uses Codex and a local model. Installation downloads dependencies. Keep the pairing URL private.

Use the [disposable project walkthrough](testing.md#disposable-project) to bind a checkpoint and verify a saved edit. Keep bindings and migration sessions private. Stock T3 does not load either integration.

### Update Workbench

Workbench has no official T3 updater. Keep the stock app separate. In ETRA on GitHub, open **Actions**, select **T3 compatibility** and choose **Run workflow**. To enable the Monday check at 06:17 UTC, set the ETRA repository variable `T3_COMPATIBILITY_WEEKLY=true`.

The workflow in `.github/workflows/t3-compatibility.yml` tries to merge the latest stable upstream release into a temporary copy of `etra`. It runs every T3 test file that the fork changes and builds the desktop, server and web bundles on Linux with read-only repository access. A scheduled run skips the T3 tests and build if the fork already contains the release. The workflow never pushes, publishes or installs an update.

1. Stop Workbench and [back up](#update-and-recover) the profile, working copies and stores. Keep the current build. Save local source changes on a branch and record the ETRA and fork commits.
2. Create a test branch from `etra` that includes your changes. Merge the reviewed upstream tag from the workflow log into that branch. Resolve conflicts and inspect the diff. Leave `main` unchanged.
3. [Build the candidate](../integrations/t3/fork/README.md) separately. Use a fresh profile and [test a save, restart and restore](testing.md#managed-t3) on disposable files. Check that the selected provider uses the assigned copy. Only then merge the tested branch into `etra` and switch builds.
4. To go back, stop the new build and preserve each new edit and receipt. Return to the previous build and its untouched profile and stores. If you need to restore a service backup, bind the restored store in a fresh profile.

## Update and recover

Stop writers. Check their last receipts. Use [service backup and verification](../service/docs/recovery.md) for each project and the stock store. Back up the migration session and the stopped T3 home separately, including the profile, registry, settings and writer folders. Retain the matching binaries. A service backup alone cannot restore those external files.

Restore into a new folder for the upgrade trial. Compare an old checkpoint byte for byte and check decisions, open observations, unit history and pending orders where present. A service restore disconnects writers and grants. Use a fresh T3 installation and bind a new project to the restored checkpoint. Keep the trial separate from the active stock authority. Follow [stock recovery](../service/docs/library.md#shared-stock) before resuming stock writes. Do not run two authorities.

Check the [bridge upgrade rules](../integrations/t3/bridge/README.md#set-up) if you used the earlier T3 trial. An old bridge cannot read an upgraded registry. If a rollback is necessary, retain the newer files and receipts separately. Restore the earlier backup with the matching build. Do not open a newer store with an older service.

Choose the new version and repeat the download and installation. Pin the tool version in integration jobs. Test an update in a fresh clone with full history. Run `etra check`, `etra check --config ID@REV` and `etra verify NAME` for existing releases. Review new findings before changing your integration job.

The CLI leaves old commits untouched. See [release formats and recovery](integration.md#freeze-and-recover) for compatibility, old evidence conflicts, directory moves and missing Git history. Do not edit a saved record to make an old release pass.

To uninstall, first check that no binding depends on the installation. Remove its executables, app and `PATH` entry. Keep `.engtrace/` with the design. Manage [local activity](activity.md), T3 data and `etrad` project folders separately.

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
