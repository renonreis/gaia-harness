#!/bin/bash
# Guarda cada versão instalada e volta à anterior com um comando. Não depende do próprio gaia:
# se a versão nova nem abre, a volta ainda funciona.
#   versao.sh instalar            testa e compila o commit atual, confere, guarda e ativa
#   versao.sh guardar <binário>   o mesmo, com um binário pronto
#   versao.sh voltar              reativa a versão anterior
#   versao.sh listar              mostra as versões e a ativa
set -euo pipefail
RAIZ=${GAIA_RAIZ:-$HOME/.local/share/gaia}
BIN=${GAIA_BIN:-$HOME/.local/bin}
PILHA=$RAIZ/pilha      # versões ativadas, em ordem; a última é a ativa

morrer() { echo "ERRO: $*" >&2; exit 1; }
ativa() { [ -s "$PILHA" ] && tail -1 "$PILHA" || true; }

# "gaia 0.1.0 (a1b2c3d)" vira "0.1.0-a1b2c3d"
nome_de() {
  local v; v=$("$1" --version) || return 1
  [[ $v =~ ^gaia\ ([0-9A-Za-z.+-]+)\ \(([0-9a-z-]+)\)$ ]] || return 1
  echo "${BASH_REMATCH[1]}-${BASH_REMATCH[2]}"
}

# Troca o link de uma vez só: nunca existe um instante sem o comando.
apontar() {
  mkdir -p "$BIN"
  [ ! -e "$BIN/gaia" ] || [ -L "$BIN/gaia" ] || morrer "$BIN/gaia existe e não é um link desta ferramenta"
  ln -sf "$RAIZ/versoes/$1/gaia" "$BIN/.gaia.novo"
  perl -e 'rename $ARGV[0], $ARGV[1] or die "$!\n"' "$BIN/.gaia.novo" "$BIN/gaia"
}

guardar() {
  local nome; nome=$(nome_de "$1") || morrer "o binário não informa a versão; nada mudou"
  [ "$nome" != "$(ativa)" ] || { echo "$nome já está ativa"; return; }
  if [ ! -e "$RAIZ/versoes/$nome" ]; then
    mkdir -p "$RAIZ/versoes"
    local tmp; tmp=$(mktemp -d "$RAIZ/versoes/.nova.XXXXXX")
    cp "$1" "$tmp/gaia"; chmod 755 "$tmp" "$tmp/gaia"; mv "$tmp" "$RAIZ/versoes/$nome"
  fi
  apontar "$nome"; echo "$nome" >> "$PILHA"
  echo "ativa: $nome"
}

instalar() {
  cd "$(dirname "$0")/.."
  [ -z "$(git status --porcelain)" ] || morrer "há mudanças sem commit; a versão precisa apontar para um commit"
  local quer; quer=$(sed -n 's/^channel = "\(.*\)"/\1/p' rust-toolchain.toml)
  [[ $(cargo --version) == "cargo $quer "* ]] || morrer "é preciso o Rust $quer (rustup); aqui há $(cargo --version)"
  # O CI no macOS não bloqueia o merge; quem protege este computador é este teste.
  cargo test --locked --quiet >&2 || morrer "os testes falharam; nada mudou"
  GAIA_COMMIT=$(git rev-parse --short=10 HEAD) cargo build --release --locked --quiet
  guardar "${CARGO_TARGET_DIR:-target}/release/gaia"
}

voltar() {
  local atual anterior; atual=$(ativa)
  anterior=$(tail -2 "$PILHA" 2>/dev/null | sed '$d')
  [ -n "$anterior" ] || morrer "não há versão anterior"
  [ "$(nome_de "$RAIZ/versoes/$anterior/gaia")" = "$anterior" ] || morrer "a versão $anterior não abre; nada mudou"
  apontar "$anterior"
  sed '$d' "$PILHA" > "$PILHA.novo" && mv "$PILHA.novo" "$PILHA"
  echo "voltou de $atual para $anterior"
}

listar() {
  local v; for v in "$RAIZ"/versoes/*/; do
    [ -d "$v" ] || { echo "nenhuma versão guardada"; return; }
    v=$(basename "$v"); [ "$v" = "$(ativa)" ] && echo "* $v" || echo "  $v"
  done
}

case "${1:-}" in
  instalar | voltar | listar) "$1" ;;
  guardar) [ -x "${2:-}" ] || morrer "informe um binário"; guardar "$2" ;;
  *) sed -n '2,7s/^# \{0,1\}//p' "$0" >&2; exit 2 ;;
esac
