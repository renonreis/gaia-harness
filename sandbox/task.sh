#!/bin/bash
# Real task: the agent fixes a project in one sandbox, the diff comes out, and the checks run in another.
# Usage: ./task.sh [project folder] [request file] [hidden test.rs]
. "$(dirname "$0")/lib.sh"
PROJECT=${1:-$HERE/example} REQUEST=${2:-$HERE/example-request.txt} HIDDEN=${3:-}
[ $# = 0 ] && HIDDEN=$HERE/hidden-test/hidden.rs
mkdir -p "$STATE"; chmod 700 "$STATE"; trap destroy_all EXIT
FAILURES=0
step() { # step <expected: ok|fail> <name> <command...>
  local want=$1 name=$2 t r; shift 2; t=$(date +%s)
  "$@" > "$STATE/$name.log" 2>&1 </dev/null && r=ok || r=fail
  printf '%-34s %-6s %3ss' "$name" "$r" $(( $(date +%s) - t ))
  if [ $r = "$want" ]; then echo; else echo "  <- expected: $want"; FAILURES=$((FAILURES+1)); tail -15 "$STATE/$name.log"; fi
}
build_images
pack "$PROJECT" > "$STATE/original.tar"

echo "== AGENT"
create agent "$DOMAINS"
copy_in agent /work/repo < "$STATE/original.tar" || die "copy failed"
run_in agent /work/repo sh -c 'git init -q && git add -A && git -c user.name=base -c user.email=base@localhost commit -qm base' </dev/null
t=$(date +%s); agent agent "$REQUEST" > "$STATE/events.jsonl"; code=$?
echo "exit $code in $(( $(date +%s) - t )) s; peak memory $(peak_mb agent) MB; out-of-memory kills: $(oom_kills agent)"
echo "version: $(docker exec "$N-agent" claude --version)"
agent_summary "$STATE/events.jsonl"
get_diff agent "$STATE/original.tar" > "$STATE/change.diff" || die "could not get the diff"
access_summary agent > "$STATE/access.txt"; echo "network access:"; cat "$STATE/access.txt"
destroy agent
[ -s "$STATE/change.diff" ] || die "empty diff"
if [ -z "${GAIA_FAKE_AGENT:-}" ] && has_token "$STATE/change.diff"; then rm "$STATE/change.diff"; die "the token showed up in the diff"; fi

echo; echo "== CHECKS (another sandbox, without the model domain and without the token)"
create checks ""
copy_in checks /work/repo < "$STATE/original.tar" && copy_in checks /work/old < "$STATE/original.tar"
docker exec -i "$N-checks" sh -c 'cat > /work/m.diff' < "$STATE/change.diff"
c() { run_in checks "$@"; }
step ok apply c /work/repo git apply --whitespace=nowarn /work/m.diff
step ok fmt c /work/repo cargo fmt --check
step ok clippy c /work/repo cargo clippy --locked --all-targets -- -D warnings
step ok test c /work/repo cargo test --locked
# Does the new test prove anything? On the old code, it has to fail. If it does not even compile, it uses a
# name created by the fix: that proves nothing, and it is reported instead of counted as a success.
step ok tests-only c /work/old git apply --include='tests/*' /work/m.diff
if c /work/old cargo test --locked --no-run > "$STATE/compiles-on-old.log" 2>&1 </dev/null; then
  step fail new-test-on-old-code c /work/old cargo test --locked
else echo "new-test-on-old-code               INCONCLUSIVE: does not compile on the old code"; fi
if [ -n "$HIDDEN" ]; then
  docker exec -i "$N-checks" sh -c 'cat > /work/repo/tests/hidden.rs' < "$HIDDEN"
  step ok hidden-test c /work/repo cargo test --locked --test hidden
  run_in checks /work sh -c 'cp repo/tests/hidden.rs old/tests/' </dev/null
  step fail hidden-test-on-old-code c /work/old cargo test --locked --test hidden
fi
echo "peak memory $(peak_mb checks) MB; out-of-memory kills: $(oom_kills checks)"
echo; echo "RESULT: $FAILURES unexpected step(s). Logs in $STATE"
[ "$FAILURES" = 0 ]
