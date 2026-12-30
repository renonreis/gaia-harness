# A sandbox made of folders, for tests that run anywhere. It isolates nothing: gaia only accepts it with a fake agent.
. "$GAIA_REAL_LAYER"
D=$GAIA_STATE/fake/$N

slow() { [ ! -e "$GAIA_STATE/slow-start" ] || sleep 1.3; }
build_images() { [ ! -e "$GAIA_STATE/docker-down" ] || { echo 'no Docker' >&2; return 1; }; slow; }
create() { slow; echo "$1 $CPUS $MEMORY" >> "$GAIA_STATE/sizes"; echo "$1 $GAIA_STACK" >> "$GAIA_STATE/created"; mkdir -p "$D-$1/work"; }
limits() { echo "${GAIA_CPUS:-5} ${GAIA_MEMORY:-7g}"; }
copy_in() { mkdir -p "$D-$1$2" && tar -xf - -C "$D-$1$2"; }
# Each command gets its own process group, so that destroying the sandbox also ends its children.
run_in() {
  local s=$D-$1 d=$2 p; shift 2
  set -m; (cd "$s$d" && exec sh -c 'echo $$ >> "$0" && exec "$@"' "$s/pids" "$@") <&0 & p=$!
  wait $p
}
# With 3, there is no space. With anything else, there is no answer.
host_disk() { [ "$(cat "$GAIA_STATE/disk" 2>/dev/null)" != 3 ] || disk; }
disk() {
  [ ! -e "$GAIA_STATE/docker-full" ] || [ ! -e "$D-agent/work/repo/gaia.toml" ] || { echo "no disk of Docker is free on this computer" >&2; return 3; }
  [ ! -e "$GAIA_STATE/used" ] || { echo "the sandbox used more than 1 MB of disk" >&2; return 3; }
  [ ! -e "$GAIA_STATE/disk" ] || { echo "no disk left is free on this computer" >&2; return "$(cat "$GAIA_STATE/disk")"; }
}
fits() { echo "fits $MEMORY next to ${1:-the default}" >> "$GAIA_STATE/sizes"; [ ! -e "$GAIA_STATE/no-room" ] || { echo "9 MB are missing" >&2; return 3; }; }
has_token() { [ ! -e "$GAIA_STATE/slow-search" ] || { touch "$GAIA_STATE/../writing"; sleep 5; }; grep -q MODEL-TOKEN "$1"; }
get_diff() {
  echo "$3" >> "$GAIA_STATE/diffs"
  [ ! -e "$GAIA_STATE/no-memory" ] || [ "${3:-}" = copy ] || { echo 'all of its 1 MB of memory' >&2; return 4; }
  [ ! -e "$GAIA_STATE/large" ] || { echo 'the change is too large' >&2; return 3; }
  local t=$D-${3:-diff}; rm -rf "$t"; mkdir -p "$t"; tar -xf "$2" -C "$t"
  (cd "$t" && git init -q && git add -A && git -c user.name=a -c user.email=a@localhost commit -qm base
   export GIT_DIR=$t/.git GIT_WORK_TREE=$D-$1/work/repo; git add -A && git diff --cached --binary)
}
# The folder leaves its place first: a command that is just starting then fails, instead of being left behind.
destroy() {
  [ ! -e "$GAIA_STATE/slow-destroy" ] || { touch "$GAIA_STATE/../writing"; sleep 5; }
  local p gone=${D%/*}/.gone-$N-$1; mv "$D-$1" "$gone" 2>/dev/null || return 0
  for p in $(cat "$gone/pids" 2>/dev/null); do kill -9 -- "-$p" 2>/dev/null; done
  # A copy that was being made may still be writing there.
  until rm -rf "$gone" 2>/dev/null; do sleep 0.1; done
}
destroy_all() { local s; [ ! -e "$GAIA_STATE/docker-down" ] || return 1; for s in "$D"-*; do destroy "${s#"$D"-}"; done; }
