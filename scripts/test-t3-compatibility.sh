#!/usr/bin/env bash
# Use real Git repositories. Only the GitHub release response is a fixture.
set -euo pipefail

check=$(cd "$(dirname "$0")" && pwd)/check-t3-compatibility.sh
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
export GIT_CONFIG_GLOBAL="$PWD/gitconfig" GIT_CONFIG_NOSYSTEM=1 GIT_ALLOW_PROTOCOL=file
git config --global user.name "Compatibility test"
git config --global user.email test@example.invalid
git config --global uploadpack.allowFilter true
git config --global url."file://$PWD/upstream".insteadOf https://github.com/pingdotgg/t3code.git
git config --global url."file://$PWD/fork".insteadOf https://github.com/Anton-M-R/t3code.git

git init -q -b main upstream
echo base > upstream/shared
git -C upstream add shared
git -C upstream commit -qm base
git -C upstream tag v1.0.0
git clone -q upstream fork
git -C fork switch -qc etra
echo fork > fork/shared
git -C fork commit -qam fork
fork_head=$(git -C fork rev-parse HEAD)

echo release > upstream/new
git -C upstream add new
git -C upstream commit -qm release
git -C upstream tag -a v1.1.0 -m release
echo conflict > upstream/shared
git -C upstream commit -qam conflict
git -C upstream tag v1.1.1

trial() (
    mkdir "$1"
    cd "$1"
    export GITHUB_EVENT_NAME="$2" GITHUB_OUTPUT="$PWD/output" GITHUB_STEP_SUMMARY="$PWD/summary"
    bash "$check" <<< "{\"draft\":false,\"prerelease\":false,\"tag_name\":\"$3\"}"
)

trial current schedule v1.0.0
grep -qx 'build=false' current/output
trial manual workflow_dispatch v1.0.0
grep -qx 'build=true' manual/output
grep -q 'already contains v1.0.0' manual/summary
test "$(cat manual/t3/shared)" = fork

trial clean schedule v1.1.0
grep -qx 'build=true' clean/output
grep -q 'Trial merge' clean/summary
grep -qx "base=$(git -C upstream rev-parse v1.0.0)" clean/output
test "$(cat clean/t3/shared)" = fork
test "$(cat clean/t3/new)" = release
test "$(git -C clean/t3 rev-parse HEAD)" = "$fork_head"

if trial conflict schedule v1.1.1 > conflict.log 2>&1; then
    echo "Expected a merge conflict" >&2
    exit 1
fi
grep -Fiq conflict conflict/summary
test "$(git -C fork rev-parse HEAD)" = "$fork_head"

if trial unsafe workflow_dispatch 'v1.1.0\nbuild=true' > unsafe.log 2>&1; then
    echo "Accepted an invalid release tag" >&2
    exit 1
fi
test ! -e unsafe/t3
echo "T3 compatibility checks passed."
