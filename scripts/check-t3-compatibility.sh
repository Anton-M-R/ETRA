#!/usr/bin/env bash
# Read the GitHub release JSON from stdin. Run in a disposable directory.
set -euo pipefail

report() {
    echo "$1" | tee -a "${GITHUB_STEP_SUMMARY:-/dev/null}"
}

if ! tag=$(jq -er 'select(.draft == false and .prerelease == false) | .tag_name') ||
    [[ ! "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    echo "Expected a published stable T3 release with a vMAJOR.MINOR.PATCH tag." >&2
    exit 1
fi

# Fetch the exact branch and tag from their respective owners. Keep the full
# commit history for the merge base, but delay downloading file contents.
mkdir t3
cd t3
git init -q
git remote add fork https://github.com/Anton-M-R/t3code.git
git fetch --no-tags --filter=blob:none fork refs/heads/etra
fork=$(git rev-parse --verify 'FETCH_HEAD^{commit}')
git fetch --no-tags https://github.com/pingdotgg/t3code.git "refs/tags/$tag"
release=$(git rev-parse --verify 'FETCH_HEAD^{commit}')
report "Checking T3 $tag ($release) against etra ($fork)."

needs_merge=true
if git merge-base --is-ancestor "$release" "$fork"; then
    needs_merge=false
    report "The fork already contains $tag."
    if [[ "${GITHUB_EVENT_NAME:-}" == schedule ]]; then
        report "Skipped tests and build. Run the workflow manually to check the current fork."
        echo "build=false" >> "${GITHUB_OUTPUT:-/dev/null}"
        exit 0
    fi
fi

# T3 keeps thousands of unrelated reference files in .repos.
git sparse-checkout set --no-cone '/*' '!/.repos/'
git checkout --quiet --detach "$fork"
if [[ "$needs_merge" == true ]]; then
    if ! git -c user.name=ETRA -c user.email=checks@example.invalid \
        merge --no-commit --no-ff "$release"; then
        report "Cannot merge $tag into etra. Check the log for conflicts before updating the fork."
        git diff --name-only --diff-filter=U
        exit 1
    fi
    report "Trial merge of $tag into etra succeeded. The fork is unchanged."
fi
{
    echo "build=true"
    echo "base=$(git merge-base "$release" "$fork")"
} >> "${GITHUB_OUTPUT:-/dev/null}"
