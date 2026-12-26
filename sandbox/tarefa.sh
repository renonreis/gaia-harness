#!/bin/bash
# Tarefa real: o agente corrige um projeto em um sandbox, o diff sai e os checks rodam em outro.
# Uso: HARNESS_TOKEN_ARQUIVO=<arquivo> ./tarefa.sh [pasta do projeto] [arquivo do pedido] [gabarito.rs]
. "$(dirname "$0")/lib.sh"
PROJETO=${1:-$AQUI/exemplo} PEDIDO=${2:-$AQUI/pedido-exemplo.txt} GABARITO=${3:-}
[ $# = 0 ] && GABARITO=$AQUI/gabarito/gabarito.rs
mkdir -p "$ESTADO"; chmod 700 "$ESTADO"; trap destruir_tudo EXIT
FALHAS=0
passo() { # passo <esperado: ok|falha> <nome> <comando...>
  local quer=$1 nome=$2 t r; shift 2; t=$(date +%s)
  "$@" > "$ESTADO/$nome.log" 2>&1 </dev/null && r=ok || r=falha
  printf '%-34s %-6s %3ss' "$nome" "$r" $(( $(date +%s) - t ))
  if [ $r = "$quer" ]; then echo; else echo "  <- esperado: $quer"; FALHAS=$((FALHAS+1)); tail -15 "$ESTADO/$nome.log"; fi
}
preparar_imagens
empacotar "$PROJETO" > "$ESTADO/original.tar"

echo "== AGENTE"
criar agente "$DOMINIOS"
copiar agente /work/repo < "$ESTADO/original.tar" || morrer "cópia falhou"
executar agente /work/repo sh -c 'git init -q && git add -A && git -c user.name=base -c user.email=base@localhost commit -qm base' </dev/null
t=$(date +%s); agente agente "$PEDIDO" > "$ESTADO/eventos.jsonl"; saida=$?
echo "saída $saida em $(( $(date +%s) - t )) s; pico de memória $(pico_mb agente) MB; mortes por memória: $(faltou_memoria agente)"
echo "versão: $(docker exec "$N-agente" claude --version)"
resumo_do_agente "$ESTADO/eventos.jsonl"
trazer_diff agente "$ESTADO/original.tar" > "$ESTADO/mudanca.diff" || morrer "o diff não saiu"
uso_de_acessos agente > "$ESTADO/acessos.txt"; echo "acessos:"; cat "$ESTADO/acessos.txt"
destruir agente
[ -s "$ESTADO/mudanca.diff" ] || morrer "diff vazio"
if [ -z "${HARNESS_AGENTE_FALSO:-}" ] && tem_token "$ESTADO/mudanca.diff"; then rm "$ESTADO/mudanca.diff"; morrer "o token apareceu no diff"; fi

echo; echo "== CHECKS (outro sandbox, sem o domínio do modelo e sem token)"
criar checks ""
copiar checks /work/repo < "$ESTADO/original.tar" && copiar checks /work/antigo < "$ESTADO/original.tar"
docker exec -i "$N-checks" sh -c 'cat > /work/m.diff' < "$ESTADO/mudanca.diff"
c() { executar checks "$@"; }
passo ok aplicar c /work/repo git apply --whitespace=nowarn /work/m.diff
passo ok fmt c /work/repo cargo fmt --check
passo ok clippy c /work/repo cargo clippy --locked --all-targets -- -D warnings
passo ok test c /work/repo cargo test --locked
# O teste novo prova algo? No código antigo, ele tem que falhar. Se nem compila, é porque usa um nome
# criado na correção: isso não prova nada, e é dito em vez de contar como acerto.
passo ok so-os-testes c /work/antigo git apply --include='tests/*' /work/m.diff
if c /work/antigo cargo test --locked --no-run > "$ESTADO/compila-no-antigo.log" 2>&1 </dev/null; then
  passo falha teste-novo-no-codigo-antigo c /work/antigo cargo test --locked
else echo "teste-novo-no-codigo-antigo        INCONCLUSIVO: não compila no código antigo"; fi
if [ -n "$GABARITO" ]; then
  docker exec -i "$N-checks" sh -c 'cat > /work/repo/tests/gabarito.rs' < "$GABARITO"
  passo ok gabarito c /work/repo cargo test --locked --test gabarito
  executar checks /work sh -c 'cp repo/tests/gabarito.rs antigo/tests/' </dev/null
  passo falha gabarito-no-codigo-antigo c /work/antigo cargo test --locked --test gabarito
fi
echo "pico de memória $(pico_mb checks) MB; mortes por memória: $(faltou_memoria checks)"
echo; echo "RESULTADO: $FALHAS passo(s) fora do esperado. Registro em $ESTADO"
[ "$FALHAS" = 0 ]
