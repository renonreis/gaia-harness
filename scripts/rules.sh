#!/bin/bash
# Rules for commits and PRs. The hook and CI both use this file.
#   rules.sh text  < message       rejects co-authorship and AI attribution, in English and Portuguese
#   rules.sh title < title         the same, and requires Conventional Commits
#   rules.sh commits <range>       applies "text" to each commit, including author and committer
#   rules.sh merge <PR number>     run before merging: checks what GitHub is going to record
set -euo pipefail

text() {
  perl -0777 -e '
    my $text = <STDIN> // "";
    $text =~ s/\xe2\x80[\x8b-\x8f]|\xef\xbb\xbf|\xc2\xad//g;    # invisible characters
    my $ai = qr/\b(?:claude|anthropic|chatgpt|openai|gpt|copilot|gemini|codex|devin|aider|llm|ai|ia)\b/i;
    my $made = qr/\b(?:generated|written|created|made|built|authored|assisted|(?:gerad|escrit|criad|feit)[oa]s?)/i;
    my $by = qr/(?:with|by|using|via|com|por|pel[oa])\b/i;
    my @rules = (
      ["co-authorship",    qr/(?<![a-z])co[^a-z\n]{0,6}(?:authored|written|developed)[^a-z\n]{0,6}by/i],
      ["co-authorship",    qr/^[^a-z\n]*co-?autor(?:ia|es|as?)?\b[^a-z\n]*:/im],
      ["attribution line", qr/^[^a-z\n]*(?:generated|gerad[oa]s?)\s+$by/im],
      ["AI attribution",   qr/$made\s+$by[^\n]{0,30}?$ai/i],
      ["AI attribution",   qr/^[^a-z\n]*[a-z]+(?:-[a-z]+)*-(?:by|with)\s*:[^\n]*(?:$ai|\bcursor\b)/im],
      ["AI session",       qr/^[^a-z\n]*(?:claude|codex|cursor|copilot)-[a-z-]+\s*:/im],
      ["AI address",       qr/\@(?:[a-z0-9-]+\.)*anthropic\.com|cursoragent\@|\+copilot\@|claude\.ai\/code|claude\.com\/claude-code/i],
      ["robot",            qr/\xf0\x9f\xa4\x96/],
    );
    my %found;
    for my $r (@rules) { $found{$r->[0]} = $1 if $text =~ /($r->[1])/ }
    for my $name (sort keys %found) {
      (my $excerpt = $found{$name}) =~ s/\s+/ /g;
      print STDERR "FORBIDDEN ($name): $excerpt\n";
    }
    exit(%found ? 1 : 0);
  '
}

title() {
  local t; t=$(cat)
  text <<< "$t" || return 1
  local types='feat|fix|docs|refactor|perf|test|build|ci|chore|style|revert'
  if [[ $t == *$'\n'* ]] || ! grep -qE "^($types)(\([a-z0-9._/-]+\))?!?: [^ ].*$" <<< "$t"; then
    echo "TITLE does not follow Conventional Commits. Example: \"feat(sandbox): limit the disk\"" >&2; return 1
  fi
}

commits() {
  local list c bad=0 n=0
  list=$(git rev-list "$@")
  for c in $list; do
    n=$((n + 1))
    git log -1 --format='%an <%ae>%n%cn <%ce>%n%B' "$c" | text || { echo "  in commit $c" >&2; bad=$((bad + 1)); }
  done
  echo "$n commit(s) checked, $bad with problems"
  [ "$bad" = 0 ]
}

# On squash, GitHub adds co-authors on its own when the commit author and the account e-mail differ.
# CI cannot see that text before the merge, and rejecting the message requires the Enterprise plan.
merge() {
  local data emails title body bad=0
  # shellcheck disable=SC2016
  data=$(gh api graphql -F owner='{owner}' -F repo='{repo}' -F n="$1" -f query='
    query($owner: String!, $repo: String!, $n: Int!) { repository(owner: $owner, name: $repo) {
      viewerDefaultCommitEmail viewerPossibleCommitEmails
      pullRequest(number: $n) { viewerMergeHeadlineText(mergeType: SQUASH) viewerMergeBodyText(mergeType: SQUASH) } } }')
  # With a private e-mail on the account, GitHub answers null and an empty list, and records the noreply.
  data=$(perl -MJSON::PP -0777 -e '
    my $r = decode_json(<STDIN>)->{data}{repository};
    my $p = $r->{pullRequest};
    exists $r->{viewerDefaultCommitEmail} && $r->{viewerPossibleCommitEmails} && defined $p->{viewerMergeBodyText}
      or die "incomplete response from GitHub\n";
    my @real = grep { defined && !/\@users\.noreply\.github\.com$/ }
      $r->{viewerDefaultCommitEmail}, @{ $r->{viewerPossibleCommitEmails} };
    binmode STDOUT, ":utf8";
    print scalar(@real), "\n$p->{viewerMergeHeadlineText}\n$p->{viewerMergeBodyText}";
  ' <<< "$data")
  { IFS= read -r emails; IFS= read -r title; body=$(cat); } <<< "$data"
  title <<< "$title" || bad=1
  [ -z "$body" ] || { echo "MESSAGE is not empty: $body" >&2; bad=1; }
  [ "$emails" = 0 ] || { echo "E-MAIL: the merge may record an e-mail that is not the noreply" >&2; bad=1; }
  [ "$bad" = 0 ] && echo "ready to merge: $title"
}

case "${1:-}" in
  text | title) "$1" ;;
  commits) shift; commits "$@" ;;
  merge) merge "${2:?PR number required}" ;;
  *) sed -n '2,6s/^# \{0,1\}//p' "$0" >&2; exit 2 ;;
esac
