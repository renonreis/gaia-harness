#!/bin/bash
# Keeps every installed version and goes back to the previous one with one command. Does not depend on
# gaia itself: if the new version does not even start, going back still works.
#   version.sh install         tests and builds the current commit, checks it, saves it and activates it
#   version.sh save <binary>   the same, with a ready-made binary
#   version.sh rollback        reactivates the previous version
#   version.sh list            shows the versions and the active one
set -euo pipefail
ROOT=${GAIA_ROOT:-$HOME/.local/share/gaia}
BIN=${GAIA_BIN:-$HOME/.local/bin}
STACK=$ROOT/stack      # activated versions, in order; the last one is active
LOG=${GAIA_STATE:-${HOME:-}/.local/state/gaia}/installs.log      # one line for each installation
[[ $LOG == /* ]] || LOG=$PWD/$LOG      # `install` changes folder

die() { echo "ERROR: $*" >&2; exit 1; }
active() { [ -s "$STACK" ] && tail -1 "$STACK" || true; }

# "gaia 0.1.0 (a1b2c3d)" becomes "0.1.0-a1b2c3d"
name_of() {
  local v; v=$("$1" --version) || return 1
  [[ $v =~ ^gaia\ ([0-9A-Za-z.+-]+)\ \(([0-9a-z-]+)\)$ ]] || return 1
  echo "${BASH_REMATCH[1]}-${BASH_REMATCH[2]}"
}

# Swaps the link in a single step: there is never a moment without the command.
point_to() {
  mkdir -p "$BIN"
  [ ! -e "$BIN/gaia" ] || [ -L "$BIN/gaia" ] || die "$BIN/gaia exists and is not a link created by this tool"
  ln -sf "$ROOT/versions/$1/gaia" "$BIN/.gaia.new"
  perl -e 'rename $ARGV[0], $ARGV[1] or die "$!\n"' "$BIN/.gaia.new" "$BIN/gaia"
}

save() {
  local name; name=$(name_of "$1") || die "the binary does not report its version; nothing changed"
  [ "$name" != "$(active)" ] || { echo "$name is already active"; return; }
  if [ ! -e "$ROOT/versions/$name" ]; then
    mkdir -p "$ROOT/versions"
    local tmp; tmp=$(mktemp -d "$ROOT/versions/.new.XXXXXX")
    cp "$1" "$tmp/gaia"; chmod 755 "$tmp" "$tmp/gaia"; mv "$tmp" "$ROOT/versions/$name"
  fi
  point_to "$name"; echo "$name" >> "$STACK"
  echo "active: $name"
}

# Adds the line of this installation, also when it failed or was interrupted. Runs in a subshell, so nothing that goes
# wrong here changes how the installation ends.
log_install() (
  tests=- build=-
  [ -z "$TESTS_FROM" ] || tests=$((${BUILD_FROM:-$SECONDS} - TESTS_FROM))
  [ -z "$BUILD_FROM" ] || build=$((${BUILD_TO:-$SECONDS} - BUILD_FROM))
  line="$(date +%Y-%m-%dT%H:%M:%S%z) $COMMIT tests=$tests build=$build total=$((SECONDS - INSTALL_FROM)) $RESULT"
  # Something else in its place, such as a pipe, could hold the installation forever.
  { mkdir -p "$(dirname "$LOG")" && { [ ! -e "$LOG" ] || [ -f "$LOG" ]; } && echo "$line" >> "$LOG"; } 2>/dev/null ||
    echo "WARNING: could not add this installation to $LOG" >&2
)

install() {
  INSTALL_FROM=$SECONDS TESTS_FROM="" BUILD_FROM="" BUILD_TO="" COMMIT=- RESULT=failed
  trap 'log_install || true' EXIT
  cd "$(dirname "$0")/.."
  COMMIT=$(git rev-parse --short=10 --verify HEAD 2>/dev/null) || COMMIT=-
  [ -z "$(git status --porcelain)" ] || die "there are uncommitted changes; a version must point to a commit"
  local want; want=$(sed -n 's/^channel = "\(.*\)"/\1/p' rust-toolchain.toml)
  [[ $(cargo --version) == "cargo $want "* ]] || die "Rust $want is required (rustup); found $(cargo --version)"
  # CI does not test on macOS; this test is what protects this computer.
  TESTS_FROM=$SECONDS
  cargo test --locked --quiet >&2 || die "the tests failed; nothing changed"
  BUILD_FROM=$SECONDS
  COMMIT=$(git rev-parse --short=10 HEAD)      # again: it may have changed during the tests
  GAIA_COMMIT=$COMMIT cargo build --release --locked --quiet
  BUILD_TO=$SECONDS
  save "${CARGO_TARGET_DIR:-target}/release/gaia"
  RESULT=ok
}

rollback() {
  local current previous; current=$(active)
  previous=$(tail -2 "$STACK" 2>/dev/null | sed '$d')
  [ -n "$previous" ] || die "there is no previous version"
  [ "$(name_of "$ROOT/versions/$previous/gaia")" = "$previous" ] || die "version $previous does not start; nothing changed"
  point_to "$previous"
  sed '$d' "$STACK" > "$STACK.new" && mv "$STACK.new" "$STACK"
  echo "went back from $current to $previous"
}

list() {
  local v; for v in "$ROOT"/versions/*/; do
    [ -d "$v" ] || { echo "no saved versions"; return; }
    v=$(basename "$v"); [ "$v" = "$(active)" ] && echo "* $v" || echo "  $v"
  done
}

case "${1:-}" in
  install | rollback | list) "$1" ;;
  save) [ -x "${2:-}" ] || die "binary required"; save "$2" ;;
  *) sed -n '2,7s/^# \{0,1\}//p' "$0" >&2; exit 2 ;;
esac
