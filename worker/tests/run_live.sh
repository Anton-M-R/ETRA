#!/bin/bash
# Run each live test in its own process, one at a time by default.
set -eu
cd "$(dirname "$0")"
: "${ETRAD_BIN:?set an absolute path}"
if [ -z "${ETRA_WORKER_TEST_HOME:-}" ]; then
    ETRA_WORKER_TEST_HOME=$(mktemp -d /private/tmp/etra-XXXXXX)
    trap 'ETRA_WORKER_HOME=$ETRA_WORKER_TEST_HOME ../etra_worker.py remove-image default
          rm -rf "$ETRA_WORKER_TEST_HOME"' EXIT
fi
export ETRA_WORKER_TEST_HOME
ETRA_WORKER_HOME=$ETRA_WORKER_TEST_HOME ../etra_worker.py setup
# Arguments select tests by name.
{ [ $# -gt 0 ] && printf '%s\n' "$@" || grep -o 'def test_[a-z_]*' test_live.py | cut -c5-; } |
    xargs -P "${ETRA_WORKER_TEST_JOBS:-1}" -I{} bash -o pipefail -c 'python3 -B test_live.py Live.{} 2>&1 | sed "s/^/{}: /"'
