#!/bin/bash
# Runs a test program without the login of the person. A test that still looks for one, or for GitHub, fails.
#   run.sh <program> [arguments]
set -u
case $1 in */debug/gaia | */release/gaia) exec "$@" ;; esac # `cargo run`

here=$(cd "$(dirname "$0")" && pwd)
folder=$(mktemp -d) || exit 1
trap 'rm -rf "$folder"' EXIT
export CARGO_HOME=${CARGO_HOME:-$HOME/.cargo} RUSTUP_HOME=${RUSTUP_HOME:-$HOME/.rustup}
export HOME=$folder GAIA_ESCAPED=$folder/escaped PATH=$here/bin:$PATH
export GIT_ALLOW_PROTOCOL=file GIT_TERMINAL_PROMPT=0 GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
unset GH_TOKEN GITHUB_TOKEN GH_ENTERPRISE_TOKEN GITHUB_ENTERPRISE_TOKEN GAIA_GITHUB_TOKEN_FILE SSH_AUTH_SOCK XDG_CONFIG_HOME

"$@"
code=$?
[ -s "$GAIA_ESCAPED" ] || exit $code
echo "A test left the simulated environment. It called:" >&2
sort -u "$GAIA_ESCAPED" >&2
exit 1
