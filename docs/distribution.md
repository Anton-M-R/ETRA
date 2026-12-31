# Build a binary archive

Use a clean Git checkout at the intended commit. The maintainer scripts and workflows are in the repository. Run the scripts on the target system with a native Rust toolchain (1.88 or later), a C compiler, Git, Bash, `jq`, `tar`, `gzip` and Python 3.11 or later. On macOS, Xcode Command Line Tools (`swift`, `swiftc`, `iconutil`, `plutil`, `codesign`) are also required to build and verify `ETRA.app`. Use the same toolchain for both steps.

```sh
bash scripts/package.sh dist
bash scripts/check-archive.sh dist
```

The first command packages only the committed source in `HEAD`, including both lockfiles (`Cargo.lock` and `service/Cargo.lock`). Local edits stay out. It checks that `etra` and `etrad` declare the same locked version, builds both executables with stripped symbols and remapped build/Cargo/home paths, and on macOS ad-hoc signs both standalone binaries before building `ETRA.app` from an isolated scratch copy by calling `bash mac/build.sh OUTPUT_DIR /absolute/path/to/etrad` (verifying that `CFBundleShortVersionString` and `ETRABuildCommit` match and `ETRA.app/Contents/MacOS/etrad` matches byte for byte).

The archive has a single top-level directory (`etra-VERSION-SUFFIX/`). It contains:

- `etra` (compatibility CLI) and `etrad` (local service binary)
- `ETRA.app` (macOS archives only, bundling `etrad`)
- Matching Rust sources, lockfiles, tests, examples and docs for both the root CLI (`src/`, `tests/`, `examples/`, `docs/`) and the service (`service/src/`, `service/tests/`, `service/docs/`, `service/examples/`)
- Python 3.11+ standard-library tools and portable qualification (`agents/`, `worker/`, `qualification/journey.py`)
- macOS app sources and build script (`mac/`)
- `LICENSE`, `BUILD.txt` (archive name, commit, `rustc -vV`, and `swift --version` on macOS) and `THIRD_PARTY/` (Rust standard library copyright and separate dependency notices for both `etra` and `etrad`)

The script sorts paths, normalizes ownership and timestamps, and remaps build, Cargo and home paths for both Rust and C compilation (including bundled SQLite). A different toolchain, linker or system image can still change the executables. Check each published archive against its own SHA-256 sum.

The second command verifies archive structure, rejects forbidden entries or leaked developer/user paths, checks the commit, both lockfiles, licenses and third-party notices. It installs `etra` and `etrad` outside the checkout and archive tree, runs smoke tests on both, rebuilds both Rust packages from the archive's shipped sources, and runs the full `etra` CLI suite and `etrad` service suite against the installed executables. It also invokes `scripts/check-python.py` to check Python 3.11+ syntax and offline unit tests in `agents/` and `worker/`, runs `qualification/journey.py --full` against the unpacked archive's default `../etrad` path, and on macOS verifies signed standalone binaries, `ETRA.app` (plist lint, version and commit metadata, exact `Contents/MacOS/etrad` helper, ad-hoc signature, system-only library links via `otool -L`) and rebuilds `ETRA.app` from the archive's shipped `mac/` and `service/` sources. Run the [optional integrations](testing.md#run-optional-integrations) where their native tools are available.

To exercise the packaging scripts locally without modifying live `dist/`, `target/` or Git state, run the self-contained contract test in a disposable scratch copy:

```sh
bash scripts/test-packaging.sh
```

## Release checks

The [Binary archives workflow](https://github.com/Anton-M-R/ETRA/actions/workflows/package.yml) runs on request (`workflow_dispatch`) with read access. It builds and tests Linux x86-64 (`ubuntu-22.04`), Linux Arm64 (`ubuntu-22.04-arm`) and Intel Mac (`macos-26-intel`) archives. Run the same two scripts locally on an Apple Silicon Mac (`Darwin-arm64`). The workflow does not publish releases.

Before publishing:

1. Check the exact commit and confirm all CI checks pass (`Check` workflow on push/PR).
2. Build and check the three CI archives via `Binary archives` (`published=false`) and download the artifacts.
3. Build and check the Apple Silicon archive locally with `bash scripts/package.sh dist && bash scripts/check-archive.sh dist`.
4. Inspect the archives, `BUILD.txt` and `THIRD_PARTY/` notices for accidental disclosure, user project paths or missing notices.
5. Place only the four archives for this version in one directory and create `SHA256SUMS` with `shasum -a 256 etra-*.tar.gz > SHA256SUMS`.
6. Tag the checked commit as `vVERSION` (for example `v0.2.0`) and create a GitHub release on that tag with the four archives and `SHA256SUMS`. **Mark every version before 1.0.0 as a prerelease on GitHub. Never mark it as `latest`.** Keep the tag and assets fixed.

After publishing, run the [Binary archives workflow](https://github.com/Anton-M-R/ETRA/actions/workflows/package.yml) on that tag (`refs/tags/vVERSION`) with `published` enabled. This verifies that `< 1.0.0` releases are marked as prereleases, downloads each matching archive and `SHA256SUMS` from the public release, verifies the SHA-256 digest and runs `scripts/check-archive.sh` again. Verify the Apple Silicon download separately on an Apple Silicon Mac. An archive that passes on a build host still needs this download check.
