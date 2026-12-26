# A sandbox made of folders, for tests that run anywhere. It isolates nothing: gaia only accepts it with a fake agent.
. "$GAIA_REAL_LAYER"
D=$GAIA_STATE/fake/$N

build_images() { :; }
create() { mkdir -p "$D-$1/work"; }
copy_in() { mkdir -p "$D-$1$2" && tar -xf - -C "$D-$1$2"; }
# Each command gets its own process group, so that destroying the sandbox also ends its children.
run_in() {
  local s=$D-$1 d=$2 p; shift 2
  set -m; (cd "$s$d" && exec sh -c 'echo $$ >> "$0" && exec "$@"' "$s/pids" "$@") <&0 & p=$!
  wait $p
}
get_diff() {
  local t=$D-diff; mkdir -p "$t"; tar -xf "$2" -C "$t"
  (cd "$t" && git init -q && git add -A && git -c user.name=a -c user.email=a@localhost commit -qm base
   export GIT_DIR=$t/.git GIT_WORK_TREE=$D-$1/work/repo; git add -A && git diff --cached --binary)
}
destroy() {
  local p; for p in $(cat "$D-$1/pids" 2>/dev/null); do kill -9 -- "-$p" 2>/dev/null; done
  rm -rf "${D:?}-$1"
}
destroy_all() { local s; for s in "$D"-*; do destroy "${s#"$D"-}"; done; }
