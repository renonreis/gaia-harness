#!/bin/bash
# Regras de commits e PRs. O hook e o CI usam este mesmo arquivo.
#   regras.sh texto  < mensagem      recusa coautoria e atribuição a IA
#   regras.sh titulo < título        o mesmo, e exige Conventional Commits
#   regras.sh commits <intervalo>    aplica "texto" a cada commit, com autor e committer
#   regras.sh merge <número do PR>   rode antes do merge: mostra o que o GitHub vai gravar
set -euo pipefail

texto() {
  perl -0777 -e '
    my $texto = <STDIN> // "";
    $texto =~ s/\xe2\x80[\x8b-\x8f]|\xef\xbb\xbf|\xc2\xad//g;    # caracteres invisíveis
    my $ia = qr/\b(?:claude|anthropic|chatgpt|openai|gpt|copilot|gemini|codex|devin|aider|llm|ai|ia)\b/i;
    my $feito = qr/\b(?:generated|written|created|made|built|authored|assisted|(?:gerad|escrit|criad|feit)[oa]s?)/i;
    my $por = qr/(?:with|by|using|via|com|por|pel[oa])\b/i;
    my @regras = (
      ["coautoria",           qr/(?<![a-z])co[^a-z\n]{0,6}(?:authored|written|developed)[^a-z\n]{0,6}by/i],
      ["coautoria",           qr/^[^a-z\n]*co-?autor(?:ia|es|as?)?\b[^a-z\n]*:/im],
      ["linha de atribuição", qr/^[^a-z\n]*(?:generated|gerad[oa]s?)\s+$por/im],
      ["atribuição a IA",     qr/$feito\s+$por[^\n]{0,30}?$ia/i],
      ["atribuição a IA",     qr/^[^a-z\n]*[a-z]+(?:-[a-z]+)*-(?:by|with)\s*:[^\n]*(?:$ia|\bcursor\b)/im],
      ["sessão de IA",        qr/^[^a-z\n]*(?:claude|codex|cursor|copilot)-[a-z-]+\s*:/im],
      ["endereço de IA",      qr/\@(?:[a-z0-9-]+\.)*anthropic\.com|cursoragent\@|\+copilot\@|claude\.ai\/code|claude\.com\/claude-code/i],
      ["robô",                qr/\xf0\x9f\xa4\x96/],
    );
    my %achados;
    for my $r (@regras) { $achados{$r->[0]} = $1 if $texto =~ /($r->[1])/ }
    for my $nome (sort keys %achados) {
      (my $trecho = $achados{$nome}) =~ s/\s+/ /g;
      print STDERR "PROIBIDO ($nome): $trecho\n";
    }
    exit(%achados ? 1 : 0);
  '
}

titulo() {
  local t; t=$(cat)
  texto <<< "$t" || return 1
  local tipos='feat|fix|docs|refactor|perf|test|build|ci|chore|style|revert'
  if [[ $t == *$'\n'* ]] || ! grep -qE "^($tipos)(\([a-z0-9._/-]+\))?!?: [^ ].*$" <<< "$t"; then
    echo "TÍTULO fora do Conventional Commits. Exemplo: \"feat(sandbox): limita o disco\"" >&2; return 1
  fi
}

commits() {
  local lista c ruins=0 n=0
  lista=$(git rev-list "$@")
  for c in $lista; do
    n=$((n + 1))
    git log -1 --format='%an <%ae>%n%cn <%ce>%n%B' "$c" | texto || { echo "  no commit $c" >&2; ruins=$((ruins + 1)); }
  done
  echo "$n commit(s) conferido(s), $ruins com problema"
  [ "$ruins" = 0 ]
}

# No squash, o GitHub acrescenta coautores sozinho quando o autor do commit e o e-mail da conta diferem.
# O CI não enxerga esse texto antes do merge, e recusar a mensagem exige o plano Enterprise.
merge() {
  local dados emails titulo corpo ruim=0
  # shellcheck disable=SC2016
  dados=$(gh api graphql -F owner='{owner}' -F repo='{repo}' -F n="$1" -f query='
    query($owner: String!, $repo: String!, $n: Int!) { repository(owner: $owner, name: $repo) {
      viewerDefaultCommitEmail viewerPossibleCommitEmails
      pullRequest(number: $n) { viewerMergeHeadlineText(mergeType: SQUASH) viewerMergeBodyText(mergeType: SQUASH) } } }')
  # Com o e-mail privado na conta, o GitHub responde null e uma lista vazia, e grava o noreply.
  dados=$(perl -MJSON::PP -0777 -e '
    my $r = decode_json(<STDIN>)->{data}{repository};
    my $p = $r->{pullRequest};
    exists $r->{viewerDefaultCommitEmail} && $r->{viewerPossibleCommitEmails} && defined $p->{viewerMergeBodyText}
      or die "resposta incompleta do GitHub\n";
    my @reais = grep { defined && !/\@users\.noreply\.github\.com$/ }
      $r->{viewerDefaultCommitEmail}, @{ $r->{viewerPossibleCommitEmails} };
    binmode STDOUT, ":utf8";
    print scalar(@reais), "\n$p->{viewerMergeHeadlineText}\n$p->{viewerMergeBodyText}";
  ' <<< "$dados")
  { IFS= read -r emails; IFS= read -r titulo; corpo=$(cat); } <<< "$dados"
  titulo <<< "$titulo" || ruim=1
  [ -z "$corpo" ] || { echo "MENSAGEM não está vazia: $corpo" >&2; ruim=1; }
  [ "$emails" = 0 ] || { echo "E-MAIL: o merge pode gravar um e-mail que não é o noreply" >&2; ruim=1; }
  [ "$ruim" = 0 ] && echo "pode fazer o merge: $titulo"
}

case "${1:-}" in
  texto | titulo) "$1" ;;
  commits) shift; commits "$@" ;;
  merge) merge "${2:?informe o número do PR}" ;;
  *) sed -n '2,6s/^# \{0,1\}//p' "$0" >&2; exit 2 ;;
esac
