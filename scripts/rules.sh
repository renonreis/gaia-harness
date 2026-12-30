#!/bin/bash
# Rules for commits and PRs. The hook and CI both use this file.
#   rules.sh text  < message       rejects co-authorship and AI attribution, in English and Portuguese
#   rules.sh title < title         the same, and requires Conventional Commits
#   rules.sh commits <range>       applies "text" to each commit, including author and committer
#   rules.sh secrets < text        rejects keys and tokens with a known format; does not repeat them
#   rules.sh pairs <range>         warns about a document that changed without its version in the other language
#   rules.sh merge <PR number>     run before merging: checks what GitHub is going to record
set -euo pipefail

text() {
  perl -0777 -e '
    my $text = <STDIN> // "";
    $text =~ s/\xe2\x80[\x8b-\x8f]|\xef\xbb\xbf|\xc2\xad|[\x01\x02]//g;    # invisible characters, and the marks below
    my $ai = qr/\b(?:claude|anthropic|chatgpt|openai|gpt|copilot|gemini|codex|devin|aider|llm|ai|ia)\b/i;
    my $made = qr/\b(?:generated|written|created|made|built|authored|assisted|(?:gerad|escrit|criad|feit)[oa]s?)/i;
    my $by = qr/(?:with|by|using|via|com|por|pel[oa])\b/i;

    # A name inside a path is not attribution. A path has a part that starts with a dot, ends in a slash or has an
    # extension from this list, which leaves out domains such as claude.ai. A link is not a path.
    my $ext = qr/(?:md|mdc|mdx|txt|rst|adoc|jsonl?|jsonc|json5|ya?ml|toml|ini|cfg|conf|env|lock|log|csv|tsv|sql|sqlite|db
      |rs|py|ipynb|[cm]?jsx?|[cm]?tsx?|vue|svelte|go|java|kt|swift|c|h|cc|cpp|hpp|cs|rb|php|lua|pl|ex|exs|nix|tf|proto
      |sh|bash|zsh|fish|ps1|bat|css|scss|html?|xml|svg|png|jpe?g|gif|webp|ico|pdf|diff|patch|tmpl|bak)/x;
    # $next is the text right after it, up to a space. If a word goes on there, the slash or the extension is not the end.
    my $is_path = sub {
      my ($p, $next) = @_;
      $p =~ s/\.+$//;
      return 0 if $p =~ m{//|[^/]\.\.|\.\.[^/]};             # link without a scheme, or an ellipsis
      return 0 if $p =~ m{^[^./][^/]*\.[a-z]{2,}\.?/}i;      # starts with a domain
      return 1 if $p =~ m{(?:^|/)\.[\w./]};
      return $next !~ /^\xc3/ if $p =~ /[\w-]\.$ext$/;       # \xc3 starts an accented letter
      return $p =~ m{/$} && $next =~ /^[\x60\x22\x27)\]}>*,;:.!?]*$/;    # only closing punctuation
    };
    # \x01 goes before each path with a name, and \x02 before each name in it. The path stays in the text and counts as
    # one character of the distance, so that it does not hide a real name that comes after it.
    my $mark = sub {
      my ($p, $link, $next) = @_;
      $p = "\x01$p" if !defined $link && $is_path->($p, $next) && $p =~ s/(?=$ai|\bcursor\b)/\x02/gi;
      return $p . ($link // "");
    };
    (my $marked = $text) =~ s{([\w./-]+)(://\S*)?(?=(\S*))}{$mark->($1, $2, $3)}ge;
    my $rest = qr/[\w.\/\x02-]*+/;
    my $near = qr/(?:\x01$rest|[^\n\x01]){0,30}?/;

    my @rules = (
      ["co-authorship",    qr/(?<![a-z])co[^a-z\n]{0,6}(?:authored|written|developed)[^a-z\n]{0,6}by/i],
      ["co-authorship",    qr/^[^a-z\n]*co-?autor(?:ia|es|as?)?\b[^a-z\n]*:/im],
      ["attribution line", qr/^[^a-z\n]*(?:generated|gerad[oa]s?)\s+$by/im],
      ["AI attribution",   qr/$made\s+(?:$by|\x01$by$rest)$near(?<!\x02)$ai/i, $marked],
      ["AI attribution",   qr/^[^a-z\n]*[a-z]+(?:-[a-z]+)*-(?:by|with)\s*:[^\n]*(?<!\x02)(?:$ai|\bcursor\b)/im, $marked],
      ["AI session",       qr/^[^a-z\n]*(?:claude|codex|cursor|copilot)-[a-z-]+\s*:/im],
      ["AI address",       qr/\@(?:[a-z0-9-]+\.)*anthropic\.com|cursoragent\@|\+copilot\@|claude\.ai\/code|claude\.com\/claude-code/i],
      ["robot",            qr/\xf0\x9f\xa4\x96/],
    );
    my %found;
    for my $r (@rules) { $found{$r->[0]} = $1 if ($r->[2] // $text) =~ /($r->[1])/ }
    for my $name (sort keys %found) {
      (my $excerpt = $found{$name}) =~ s/[\x01\x02]//g;
      $excerpt =~ s/\s+/ /g;
      print STDERR "FORBIDDEN ($name): $excerpt\n";
    }
    exit(%found ? 1 : 0);
  '
}

secrets() {
  perl -0777 -ne '
    my @rules = (
      ["GitHub token",     qr/\b(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{50,})/],
      ["Anthropic key",    qr/\bsk-ant-[A-Za-z0-9_-]{20,}/],
      ["API key",          qr/\bsk-(?:proj-)?[A-Za-z0-9_-]{32,}/],
      ["AWS key",          qr/\b(?:AKIA|ASIA)[0-9A-Z]{16}\b/],
      ["Google key",       qr/\bAIza[0-9A-Za-z_-]{35}/],
      ["Slack token",      qr/\bxox[abeoprs]-[A-Za-z0-9-]{10,}/],
      ["Stripe key",       qr/\b[rs]k_live_[A-Za-z0-9]{20,}/],
      ["private key",      qr/-----BEGIN [A-Z ]*PRIVATE KEY-----/],
      ["password in link", qr{\b[a-z][a-z0-9+.-]*://[^\s/:@]+:[^\s/:@]{6,}@}],
    );
    my $bad = 0;
    for my $r (@rules) { if (/$r->[1]/) { print STDERR "FORBIDDEN (secret): $r->[0]\n"; $bad = 1 } }
    exit $bad;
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

# Never fails: a typo in one language does not need a change in the other. The text is the one GitHub shows on the PR.
pairs() {
  local changed file other end=${1##*..}
  changed=$(git diff --name-only "$1" -- '*.md')
  while IFS= read -r file; do
    case $file in
      *.pt-BR.md) other=${file%.pt-BR.md}.md ;;
      *) other=${file%.md}.pt-BR.md ;;
    esac
    if git cat-file -e "$end:$other" 2>/dev/null && ! grep -qxF "$other" <<< "$changed"; then
      echo "::warning file=$file::$file changed, but $other did not"
    fi
  done <<< "$changed"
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
  text | title | secrets) "$1" ;;
  commits) shift; commits "$@" ;;
  pairs) pairs "${2:?range required}" ;;
  merge) merge "${2:?PR number required}" ;;
  *) sed -n '2,8s/^# \{0,1\}//p' "$0" >&2; exit 2 ;;
esac
