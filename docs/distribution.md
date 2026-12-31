# Build a binary archive

Use a clean Git checkout at the intended commit. The maintainer scripts and workflows are in the repository. Run the scripts on the target system with a native Rust toolchain, Git, Bash, jq, tar and gzip. Use the same toolchain for both steps.

```sh
bash scripts/package.sh dist
bash scripts/check-archive.sh dist
```

The first command builds the source in `HEAD`, including the lockfile. Local edits stay out. The archive has a single top-level directory. It contains the executable, matching Rust source, tests, examples, documentation and the MIT license. `BUILD.txt` identifies the commit and compiler. `THIRD_PARTY` contains separate dependency notices.

The script sorts paths, normalizes ownership and timestamps, and remaps build paths. A different toolchain, linker or system image can still change the executable. Check each published archive against its own SHA-256 sum.

The second command checks the commit, lockfile, licenses and executable version. It installs the program in a temporary directory, creates a working register and an HTML report, then runs the CLI suite against that installation. Run the [optional integrations](testing.md#run-optional-integrations) where their native tools are available.

## Release checks

The [Binary archives workflow](https://github.com/Anton-M-R/ETRA/actions/workflows/package.yml) runs on request with read access. It builds and tests Linux x86-64, Linux Arm64 and Intel Mac archives. Use the same two scripts on an Apple Silicon Mac. The workflow does not publish releases.

Before publishing, check the exact commit, inspect the files and metadata for accidental disclosure and check the license files. Create `SHA256SUMS` with `shasum -a 256 etra-*.tar.gz > SHA256SUMS` in a directory with only this version's archives. Use a new `vVERSION` tag on the checked commit. Mark every version before 1.0.0 as a prerelease on GitHub. Keep the tag and assets fixed.

After publishing, run the workflow on that tag with `published` enabled. This downloads each matching archive and its checksums from the public release. The job checks the digest and tests the installation again. Check the Apple Silicon download separately. An archive that passes on a build host still needs this download check.
