#!/bin/bash
# Rules for commits and PRs. The hook and CI both use this file.
#   rules.sh text  < message       rejects co-authorship and AI attribution, in English and Portuguese
#   rules.sh title < title         the same, and requires Conventional Commits
#   rules.sh commits <range>       applies "text" to each commit, including author and committer
#   rules.sh secrets < text        rejects keys and tokens with a known format; does not repeat them
#   rules.sh redact [events] < log  puts a marker in the place of each of them; "events" keeps each line valid JSON
#   rules.sh pairs <range>         warns about a document that changed without its version in the other language
#   rules.sh protected <action> <label>  < text of the PR    fails if gaia marked protected files and this event, of
#                                  GitHub, is not the person adding the label that approves them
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

# Used by both functions below, so what one refuses is what the other takes out.
SECRETS='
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
'

secrets() {
  perl -0777 -ne "$SECRETS"'
    my $bad = 0;
    for my $r (@rules) { if (/$r->[1]/) { print STDERR "FORBIDDEN (secret): $r->[0]\n"; $bad = 1 } }
    exit $bad;
  '
}

# Prints each line as soon as it was searched. If it does not end with 0, something may be missing.
redact() {
  perl -e "$SECRETS"'
    my ($private) = map { $_->[1] } grep { $_->[0] eq "private key" } @rules;
    my $end = qr/-----END [A-Z ]*PRIVATE KEY-----/;
    my $longest = 30_000;    # characters of a private key, with what a program may print before each line
    my $base64 = "[A-Za-z0-9+/=]";
    # \xfe, which is in no UTF-8 text, goes where each string of a list starts. Only there, up to four numbers and signs may
    # come before a line of the key, as in "12: ", "3 | " or "> ". The last two signs are arrows and bars, also escaped.
    my $sign = qr/[-+<>|:.()\[\]]|\xe2(?:\x86\x92|\x94\x82)|\xffu(?:2192|2502)\xff/;
    my $start = qr/(?:\xfe(?:[ \t]*(?:\d+|$sign)){0,4}+[ \t]*)?+/;
    $SIG{ALRM} = "DEFAULT";
    $| = 1;
    binmode $_ for *STDIN, *STDOUT;

    # Where the private key ends, given where its first line does. Without its last line, it goes up to what does not look
    # like a key.
    my $block = sub {
      my ($text, $from) = @_;
      pos($$text) = $from;
      return $+[0] if $$text =~ /$end/g && $-[0] - $from <= $longest;
      pos($$text) = $from;
      $$text =~ /\G[^\n]*$base64{40}[^\n]*/gc;
      1 while $$text =~ /\G\r?\n(?:[^\n]*$base64{40}[^\n]*|$start(?:(?:Proc-Type|DEK-Info):[^\n]*|[ \t]*$base64*[ \t]*\r?(?=\n|\z)))/gc;
      return pos $$text;
    };
    # Everything is found before anything is taken out: a key inside another one must not leave the rest of it behind.
    my $clean = sub {
      my ($text) = @_;
      while (1) {
        my (@found, @parts);
        for my $r (@rules) {
          pos($text) = 0;
          while ($text =~ /$r->[1]/g) {
            my ($from, $to) = ($-[0], $+[0]);
            pos($text) = $to = $block->(\$text, $to) if $r->[1] eq $private;
            push @found, [$from, $to, $r->[0]];
          }
        }
        return $text if !@found;
        for my $f (sort { $a->[0] <=> $b->[0] } @found) {
          if (!@parts || $f->[0] >= $parts[-1][1]) { push @parts, $f }
          elsif ($f->[1] > $parts[-1][1]) { $parts[-1][1] = $f->[1] }
        }
        my ($new, $at) = ("", 0);
        for my $p (@parts) {
          $new .= substr($text, $at, $p->[0] - $at) . "[removed: $p->[2]]";
          $at = $p->[1];
        }
        $text = $new . substr $text, $at;
      }
    };
    # The inside of a JSON string is searched as what it means: in "\nghp_", the "n" is not a letter before the key. It only
    # changes if something was found. \xff, which is in no UTF-8 text, goes around a character that stays escaped.
    my %short = (n => "\n", t => "\t", r => "\r", b => "\b", f => "\f");
    my $plain = sub {
      my ($text) = @_;
      $text =~ s{\\(?:u([0-9a-fA-F]{4})|(.))}
        {defined $1 ? hex $1 < 128 ? chr hex $1 : "\xffu$1\xff" : $short{$2} // $2}gse;
      return $text;
    };
    my $string = sub {
      my ($raw) = @_;
      my $text = $plain->($raw);
      my $new = $clean->($text);
      return $raw if $new eq $text;
      $new =~ s/\xfe//g;
      $new =~ s/(["\\])/\\$1/g;
      $new =~ s/([\x00-\x1f])/sprintf "\\u%04x", ord $1/ge;
      $new =~ s/\xff(u[0-9a-fA-F]{4})\xff/\\$1/g;
      return $new;
    };
    # Strings that follow each other in a list, each with what comes before it, its inside and its last quote. A private key
    # may have one line in each: the ones that it goes through become a single string, and only then it is taken out.
    my $strings = sub {
      my (@start, @joined);
      my $all = "";
      for my $s (@_) {
        $all .= "\n\xfe" if @start;
        push @start, length $all;
        $all .= $plain->($s->[1]);
      }
      while (@_ > 1 && $all =~ /$private/g) {
        my ($from, $to) = ($-[0], $+[0]);
        pos($all) = $to = $block->(\$all, $to);
        $joined[$_] = 1 for grep { $start[$_] > $from && $start[$_] <= $to } 1 .. $#start;
      }
      my ($new, $first) = ("", 0);
      while ($first < @_) {
        my $last = $first;
        $last++ while $joined[$last + 1];
        $new .= $_[$first][0] . "\"" . $string->(join "\\n\xfe", map { $_->[1] } @_[$first .. $last]) . $_[$last][2];
        $first = $last + 1;
      }
      return $new;
    };
    # Each field and each list apart, so that nothing goes from one to the next. A line that was cut is also searched as text.
    my $event = sub {
      my ($line) = @_;
      my $newline = $line =~ s/(\r?\n)\z// ? $1 : "";
      my ($new, $whole, $before) = ("", 1, "");
      my (@inside, @strings);
      my $flush = sub {
        $new .= $strings->(@strings) . $before;
        ($before, @strings) = ("");
      };
      pos($line) = 0;
      while (pos $line < length $line) {
        if ($line =~ /\G"/gc) {
          my $from = pos $line;
          1 while $line =~ /\G(?:[^"\\]+|\\.)/gcs;
          my $raw = substr $line, $from, pos($line) - $from;
          my $quote = $line =~ /\G"/gc ? "\"" : "";
          $whole = 0 if !$quote;
          push @strings, [$before, $raw, $quote];
          $before = "";
          $flush->() if !@inside || $inside[-1] ne "[";
        } elsif ($line =~ /\G([\s\d,:.+\-eE]+|true|false|null)/gc) {
          $before .= $1;
        } elsif ($line =~ /\G([\[\]{}])/gc) {
          my $edge = $1;
          $flush->();
          $new .= $edge;
          if ($edge =~ /[\[{]/) { push @inside, $edge } else { pop @inside }
        } else {
          $line =~ /\G([^"]+)/gc;
          $before .= $1;
          $whole = 0;
        }
      }
      $flush->();
      return ($whole ? $new : $clean->($new)) . $newline;
    };
    # A search that takes too long ends all of it, instead of holding who writes.
    my $write = sub {
      my ($search, $text) = @_;
      alarm 60;
      my $new = $search->($text);
      alarm 0;
      print $new or exit 1;
    };
    my $is_event = sub { @ARGV && $ARGV[0] eq "events" && $_[0] =~ /^\s*\{/ };
    my $is_open = sub {
      my $from;
      $from = $+[0] while $_[0] =~ /$private/g;
      return defined $from && length($_[0]) - $from <= $longest && substr($_[0], $from) !~ $end;
    };
    while (defined(my $line = <STDIN>)) {
      if ($is_event->($line)) { $write->($event, $line); next }
      # A private key has many lines, and only all of them say where it ends.
      while ($is_open->($line) && defined(my $next = <STDIN>)) {
        if ($is_event->($next)) { $write->($event, $next) } else { $line .= $next }
      }
      $write->($clean, $line);
    }
    close STDOUT or exit 1;
  ' "$@"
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

# Only the event of adding the label approves, and not the label being there: so a new commit, an edit of the text or anything
# else takes the approval away, and nothing has to write to the PR. The mark is the one in src/stage.rs.
protected() {
  local body; body=$(cat)
  if [[ $body != *"<!-- gaia: protected files -->"* ]]; then
    echo "no protected files marked"
  elif [ "$1" = labeled ] && [ "$2" = protected-approved ]; then
    echo "protected files approved"
  else
    echo "PROTECTED files wait for approval. Read them, then add the label \"protected-approved\", or remove it and add it again" >&2
    return 1
  fi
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
  redact) redact "${2:-text}" ;;
  commits) shift; commits "$@" ;;
  pairs) pairs "${2:?range required}" ;;
  protected) protected "${2:?action required}" "${3:-}" ;;
  merge) merge "${2:?PR number required}" ;;
  *) sed -n '2,11s/^# \{0,1\}//p' "$0" >&2; exit 2 ;;
esac
