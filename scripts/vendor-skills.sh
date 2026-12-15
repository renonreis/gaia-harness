#!/bin/sh
# Vendors the JSM Engineering Workflow skills into this repository.
#
#   scripts/vendor-skills.sh           copy the pinned commit into .claude/
#   scripts/vendor-skills.sh --check   show how the vendored copy differs from the pinned commit
#   scripts/vendor-skills.sh <commit>  move the pin to <commit> and copy it
#
# The pin lives in third_party/jsm-skills/COMMIT. Copying overwrites local
# edits to the vendored skills, so run --check first and keep what matters.
set -eu

UPSTREAM_URL="https://github.com/JavaScript-Mastery-Pro/skills.git"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PIN_FILE="$ROOT/third_party/jsm-skills/COMMIT"

mode="copy"
commit="$(cat "$PIN_FILE")"
case "${1:-}" in
  "") ;;
  --check) mode="check" ;;
  -*) echo "unknown option: $1" >&2; exit 2 ;;
  *) commit="$1" ;;
esac

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
git clone --quiet "$UPSTREAM_URL" "$work/upstream"
git -C "$work/upstream" checkout --quiet "$commit"
commit="$(git -C "$work/upstream" rev-parse HEAD)"

if [ "$mode" = "check" ]; then
  status=0
  for dir in "$work/upstream/skills"/*/; do
    name="$(basename "$dir")"
    diff -ru "$dir" "$ROOT/.claude/skills/$name/" || status=1
  done
  diff -ru "$work/upstream/.claude/agents/" "$ROOT/.claude/agents/" || status=1
  [ "$status" -eq 0 ] && echo "vendored skills match upstream $commit"
  exit "$status"
fi

mkdir -p "$ROOT/.claude/skills" "$ROOT/.claude/agents"
for dir in "$work/upstream/skills"/*/; do
  name="$(basename "$dir")"
  rm -rf "$ROOT/.claude/skills/$name"
  cp -R "$dir" "$ROOT/.claude/skills/$name"
done
cp "$work/upstream/.claude/agents/"*.md "$ROOT/.claude/agents/"
cp "$work/upstream/LICENSE" "$ROOT/third_party/jsm-skills/LICENSE"
echo "$commit" > "$PIN_FILE"
echo "vendored $(ls "$work/upstream/skills" | wc -l | tr -d ' ') skills from $commit"
