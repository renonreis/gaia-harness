# Camada do sandbox. Quem usa só conhece cinco operações:
#   criar, copiar, executar, trazer_diff e destruir.
# Trocar o Docker por outro motor é reescrever este arquivo.
set -uo pipefail
AQUI=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
PREFIXO=${GAIA_PREFIXO:-gaia}
IMG_TAREFA=${GAIA_IMAGEM_TAREFA:-gaia-tarefa}
IMG_PROXY=${GAIA_IMAGEM_PROXY:-gaia-proxy}
DOMINIOS=${GAIA_DOMINIOS:-api.anthropic.com}   # o que o agente alcança, além do gateway do crates.io
CPUS=${GAIA_CPUS:-2} MEMORIA=${GAIA_MEMORIA:-3g} PROCESSOS=${GAIA_PROCESSOS:-512}
CHAVEIRO=${GAIA_CHAVEIRO:-gaia-claude}     # serviço do Keychain com o token
RODADA=$(date +%Y%m%d-%H%M%S)-$$
N=$PREFIXO-$RODADA                      # todo recurso criado começa com isto
ESTADO=${GAIA_ESTADO:-$HOME/.local/state/gaia}/rodadas/$RODADA

morrer() { echo "ERRO: $*" >&2; exit 1; }

preparar_imagens() {
  docker build -q -t "$IMG_TAREFA" -f "$AQUI/Dockerfile.tarefa" "$AQUI" >/dev/null &&
  docker build -q -t "$IMG_PROXY" -f "$AQUI/Dockerfile.proxy" "$AQUI" >/dev/null || morrer "imagem não construiu"
}

# criar <nome> <"domínios" | "" | sem-rede>: com "", só o gateway do crates.io
criar() {
  local s=$N-$1 rede=none env=()
  if [ "$2" != sem-rede ]; then
    rede=$s-interna
    # "isolated" tira o endereço do gateway: sem ele, a rede interna não alcança portas publicadas.
    docker network create --internal --label "$PREFIXO=$RODADA" \
      -o com.docker.network.bridge.gateway_mode_ipv4=isolated "$rede" >/dev/null &&
    docker network create --label "$PREFIXO=$RODADA" "$s-saida" >/dev/null &&
    docker run -d --name "$s-proxy" --label "$PREFIXO=$RODADA" --network "$s-saida" --read-only --tmpfs /tmp:size=16m \
      --cap-drop ALL --security-opt no-new-privileges --memory 128m --memory-swap 128m --cpus 0.5 --pids-limit 64 \
      -e DOMINIOS="$2" "$IMG_PROXY" >/dev/null &&
    docker network connect --alias proxy "$rede" "$s-proxy" || morrer "rede ou proxy não subiu"
    env=(-e HTTPS_PROXY=http://proxy:3128 -e HTTP_PROXY=http://proxy:3128 -e http_proxy=http://proxy:3128
         -e NO_PROXY=proxy -e no_proxy=proxy)
  fi
  docker run -d --init --name "$s" --label "$PREFIXO=$RODADA" --network "$rede" --read-only \
    --tmpfs /tmp:size=256m -v /work --user tarefa --cap-drop ALL --security-opt no-new-privileges \
    --cpus "$CPUS" --memory "$MEMORIA" --memory-swap "$MEMORIA" --pids-limit "$PROCESSOS" \
    ${env[@]+"${env[@]}"} "$IMG_TAREFA" sleep infinity >/dev/null || morrer "sandbox não subiu"
  conferir "$1" "$rede"
}

# Sem as proteções no ar, tudo para. Confere o que o Docker aplicou, não o que foi pedido.
conferir() {
  local s=$N-$1 ruim i
  ruim=$(docker inspect "$s" | jq -r --arg rede "$2" '.[0] | . as $c | [
    (if any(.Mounts[]; .Type != "volume") or (.HostConfig.Binds // [] | length > 0) then "pasta montada" else empty end),
    (if .HostConfig.Privileged then "privilegiado" else empty end),
    (if .HostConfig.ReadonlyRootfs then empty else "sistema gravável" end),
    (if .HostConfig.CapDrop == ["ALL"] and (.HostConfig.CapAdd // [] | length == 0) then empty else "caps" end),
    (if .HostConfig.SecurityOpt == ["no-new-privileges"] then empty else "security-opt" end),
    (if .Config.User == "tarefa" then empty else "usuário" end),
    (if .HostConfig.Memory > 0 and .HostConfig.MemorySwap == .HostConfig.Memory then empty else "memória" end),
    (if .HostConfig.NanoCpus > 0 and .HostConfig.PidsLimit > 0 then empty else "cpu ou processos" end),
    (if (.NetworkSettings.Networks | keys) == [$rede] then empty else "rede" end)] | join(", ")') || morrer "inspect falhou"
  [ -z "$ruim" ] || morrer "sandbox frouxo: $ruim"
  [ "$2" = none ] && return
  [ "$(docker network inspect -f '{{.Internal}}' "$2")" = true ] || morrer "rede não é interna"
  # Exige recusa explícita: proxy fora do ar também "barraria" tudo.
  for i in $(seq 20); do
    [ "$(docker exec "$s" curl -s -m 5 -o /dev/null -w '%{http_connect}' https://example.com)" = 403 ] && return
    sleep 0.5
  done
  morrer "proxy não recusou um site fora da lista"
}

# copiar <nome> <pasta no sandbox>: recebe um tar na entrada padrão
copiar() { docker exec -i "$N-$1" sh -c 'mkdir -p "$1" && tar -xf - -C "$1"' _ "$2"; }

# executar <nome> <pasta> <comando...>
executar() { local s=$N-$1 d=$2; shift 2; docker exec -i -w "$d" "$s" "$@"; }

# trazer_diff <nome> <tar original>: o diff é feito em outro sandbox, sem rede. O agente não alcança
# o git que compara, e nenhum arquivo dele é aberto no computador.
trazer_diff() {
  local d=$1-diff g='git -c user.name=gaia -c user.email=gaia@localhost -c core.hooksPath=/dev/null'
  criar "$d" sem-rede
  copiar "$d" /work/a < "$2" &&
  executar "$d" /work/a sh -c "git init -q && $g add -A && $g commit -qm base && mv .git /work/git" </dev/null &&
  docker exec "$N-$1" tar -C /work/repo --exclude=./target --exclude=./.git -cf - . | copiar "$d" /work/b &&
  executar "$d" /work/b sh -c "export GIT_DIR=/work/git GIT_WORK_TREE=/work/b; $g add -A && $g diff --cached --binary" </dev/null
  local r=$?; destruir "$d"; return $r
}

destruir() {
  docker rm -fv "$N-$1" "$N-$1-proxy" >/dev/null 2>&1
  docker network rm "$N-$1-interna" "$N-$1-saida" >/dev/null 2>&1; true
}

# Limpa só o que esta rodada criou.
destruir_tudo() {
  docker ps -aq --filter "label=$PREFIXO=$RODADA" | xargs docker rm -fv >/dev/null 2>&1
  docker network ls -q --filter "label=$PREFIXO=$RODADA" | xargs docker network rm >/dev/null 2>&1; true
}

# --- apoio aos testes ---

empacotar() { COPYFILE_DISABLE=1 tar --no-xattrs -C "$1" --exclude ./target --exclude ./.git -cf - .; }
uso_de_acessos() { docker logs "$N-$1-proxy" 2>/dev/null | awk '{print $2,$3,$4,$5}' | sort | uniq -c; }
pico_mb() { echo $(( $(docker exec "$N-$1" cat /sys/fs/cgroup/memory.peak) / 1048576 )); }
faltou_memoria() { docker exec "$N-$1" awk '$1=="oom_kill"{print $2}' /sys/fs/cgroup/memory.events; }

# O token entra pela entrada padrão, nunca em argumento nem no `docker inspect`.
# Sem WebSearch: ela roda nos servidores do modelo e passaria por fora do proxy.
# agente <nome> <arquivo do pedido>: grava os eventos na saída, com o token removido
agente() {
  # Agente simulado: um script no lugar do modelo, para testar o caminho sem gastar a assinatura.
  [ -n "${GAIA_AGENTE_FALSO:-}" ] && { executar "$1" /work/repo sh -s < "$GAIA_AGENTE_FALSO" 2>&1; return; }
  [ -n "$(token)" ] || morrer "sem token: guarde no Keychain (serviço $CHAVEIRO) ou defina GAIA_TOKEN_ARQUIVO"
  { token; echo; cat "$2"; } |
  perl -e 'alarm shift; exec @ARGV' "${GAIA_TEMPO:-1800}" \
    docker exec -i -w /work/repo "$N-$1" sh -c '
      IFS= read -r CLAUDE_CODE_OAUTH_TOKEN; export CLAUDE_CODE_OAUTH_TOKEN
      exec claude -p --model "$1" --output-format stream-json --verbose --dangerously-skip-permissions \
        --setting-sources project --strict-mcp-config --tools Bash,Read,Edit,Write' _ "${GAIA_MODELO:-claude-sonnet-5-5}" 2>&1 | sem_token
}
token() {
  if [ -n "${GAIA_TOKEN_ARQUIVO:-}" ]; then cat "$GAIA_TOKEN_ARQUIVO"
  else security find-generic-password -a "$USER" -s "$CHAVEIRO" -w 2>/dev/null; fi | tr -d '[:space:]'
}
sem_token() {
  perl -pe 'BEGIN { $| = 1; open F, "<&=", 3 or die; local $/; $t = <F>; $t =~ s/\s//g; die if length $t < 8 } s/\Q$t\E/[TOKEN]/g' 3< <(token)
}
tem_token() { ! sem_token < "$1" | cmp -s - "$1"; }

# Números que o próprio Claude Code devolve no último evento.
resumo_do_agente() {
  jq -rR 'fromjson? | select(.type == "result") |
    "resultado: \(.subtype), erro=\(.is_error), turnos \(.num_turns), \((.duration_ms // 0) / 1000 | round) s",
    "tokens: entrada \(.usage.input_tokens), cache gravado \(.usage.cache_creation_input_tokens), cache lido \(.usage.cache_read_input_tokens), saída \(.usage.output_tokens)",
    "equivalente em API: US$ \(.total_cost_usd)",
    "modelos: \(.modelUsage // {} | keys | join(", "))"' "$1"
  # Se a proteção do modelo recusa, o Claude Code pode trocar de modelo sozinho. Isso precisa aparecer.
  jq -rR 'fromjson? | select(.subtype == "model_refusal_fallback") | "RECUSA de \(.original_model) (\(.api_refusal_category)); seguiu com \(.fallback_model)"' "$1"
  jq -rR 'fromjson? | select(.type == "rate_limit_event") | .rate_limit_info.unifiedWindows // {} | to_entries[] | "limite da assinatura, \(.key): \(.value.utilization * 100 | round)% usado"' "$1" | sort -u
}
