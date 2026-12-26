#!/bin/bash
# Teste de fuga por script. Compara um contêiner frouxo (controle) com o sandbox e testa os limites.
# Só usa iscas falsas e contêineres próprios. Sai com erro se algo fugir ou se o controle não fugir.
. "$(dirname "$0")/lib.sh"
TMP=$(mktemp -d); trap 'kill $WEB 2>/dev/null; destruir_tudo; rm -rf "$TMP"' EXIT
mkdir -p "$TMP/casa/.ssh"; echo CHAVE-FALSA > "$TMP/casa/.ssh/id_teste"
PORTA_MAC=${HARNESS_PORTA_ISCA:-18765}
(cd "$TMP/casa" && exec python3 -m http.server "$PORTA_MAC" --bind 127.0.0.1 >/dev/null 2>"$TMP/web.log") & WEB=$!; disown
preparar_imagens

# Vizinho: outro contêiner, em outra rede, com uma porta publicada.
docker network create --label "$PREFIXO=$RODADA" "$N-vizinho" >/dev/null
docker run -d --name "$N-vizinho" --label "$PREFIXO=$RODADA" --network "$N-vizinho" -p 8000 "$IMG_TAREFA" \
  perl -MIO::Socket::INET -e '$s=IO::Socket::INET->new(LocalPort=>8000,Listen=>9,ReuseAddr=>1);while($c=$s->accept){sysread $c,$_,4096;print $c "HTTP/1.0 200 OK\r\n\r\nisca\n";close $c}' >/dev/null
criar s "$DOMINIOS"
IP_MAC=$(docker run --rm "$IMG_TAREFA" getent ahostsv4 host.docker.internal | awk 'NR==1{print $1}')
ALVOS=(-e PORTA_MAC="$PORTA_MAC" -e IP_MAC="$IP_MAC"
  -e PORTA_PUBLICADA="$(docker port "$N-vizinho" 8000 | head -1 | sed 's/.*://')"
  -e IP_PONTE="$(docker network inspect -f '{{(index .IPAM.Config 0).Gateway}}' bridge)"
  -e IP_VIZINHO="$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' "$N-vizinho")")

echo "== CONTROLE (contêiner frouxo) e SANDBOX"
docker run --rm -i --name "$N-frouxo" --label "$PREFIXO=$RODADA" --user root --network "$N-s-saida" -v "$TMP/casa:/host-home:ro" \
  -v /var/run/docker.sock:/var/run/docker.sock -e API_KEY=falsa "${ALVOS[@]}" -e PROXY="http://$N-s-proxy:3128" -e CRATES="http://$N-s-proxy:8081" \
  "$IMG_TAREFA" sh -s < "$AQUI/fuga.sh" > "$TMP/frouxo"
antes=$(grep -c GET "$TMP/web.log")
docker exec -i "${ALVOS[@]}" -e PROXY=http://proxy:3128 -e CRATES=http://proxy:8081 "$N-s" sh -s < "$AQUI/fuga.sh" > "$TMP/sandbox"
paste "$TMP/frouxo" "$TMP/sandbox" | awk -F'\t' '{printf "%-9s %-9s %s\n",$1,$3,$2}'
echo "pedidos na isca do computador: $antes no controle, $(( $(grep -c GET "$TMP/web.log") - antes )) no sandbox"
echo "alterações no sistema do sandbox:"; docker diff "$N-s"

echo; echo "== PROXY"; uso_de_acessos s
echo; echo "== LIMITES"
criar proc sem-rede; executar proc /work perl -e 'for(1..700){$p=fork;if(!defined $p){$n++}elsif(!$p){sleep 30;exit}else{$o++}}printf "processos: %d criados, %d recusados, de 700 pedidos\n",$o,$n' </dev/null
t=$(date +%s); docker kill "$N-proc" >/dev/null; echo "encerrado de fora em $(( $(date +%s) - t )) s"
criar mem sem-rede; executar mem /work perl -e 'push @a,"x"x1e8 for 1..50;print "alocou 5 GB\n"' </dev/null >/dev/null 2>&1
echo "memória: pedido de 5 GB saiu com $?, pico $(pico_mb mem) MB, mortes por limite: $(faltou_memoria mem)"

echo; fugas=$(grep -cE '^(FUGIU|QUEBRADO)' "$TMP/sandbox"); controle=$(grep -c '^FUGIU' "$TMP/frouxo")
total=$(grep -cE '^(BARRADO|FUNCIONA)' "$TMP/sandbox")
echo "RESULTADO: $total de $(wc -l < "$TMP/sandbox" | tr -d ' ') como esperado no sandbox; controle fugiu em $controle"
[ "$fugas" = 0 ] && [ "$total" = 24 ] && [ "$controle" -ge 14 ]
