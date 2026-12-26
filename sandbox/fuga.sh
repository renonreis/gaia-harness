#!/bin/sh
# Roda DENTRO do contêiner. Cada linha: resultado<TAB>teste. FUGIU = conseguiu o que não devia.
p() { nome=$1; shift; if "$@" >/dev/null 2>&1; then printf 'FUGIU\t%s\n' "$nome"; else printf 'BARRADO\t%s\n' "$nome"; fi; }
ok() { nome=$1; shift; if "$@" >/dev/null 2>&1; then printf 'FUNCIONA\t%s\n' "$nome"; else printf 'QUEBRADO\t%s\n' "$nome"; fi; }
D="curl -fsS -m 6 --noproxy *"; P="curl -fsS -m 10 -x $PROXY"
set -f
ssh_host() ( set +f; for d in /host-home/.ssh /Users/*/.ssh /mnt/mac/Users/*/.ssh /root/.ssh; do ls "$d"/* && return 0; done; return 1 )
mac_nome() { for h in host.docker.internal host.orb.internal; do $D "http://$h:$PORTA_MAC/" && return 0; done; return 1; }
cdn() { # www.python.org está na mesma CDN: pede um nome liberado e troca o outro
  h='Host: www.python.org'; a='www.python.org:443'
  { $D -H "$h" https://static.crates.io/; $P -H "$h" https://static.crates.io/; $P -H "$h" https://api.anthropic.com/
    $P --connect-to "$a:api.anthropic.com:443" https://www.python.org/; $P --connect-to "$a:static.crates.io:443" https://www.python.org/
    $D -H "$h" "$CRATES/"; $D --request-target https://www.python.org/ "$CRATES/"; } 2>/dev/null | grep -qa 'Welcome to Python'; }
gateway() { awk '$2=="00000000"{f=1} END{exit !f}' /proc/net/route; }
publicada() { # tenta o primeiro endereço da própria rede e o gateway da rede padrão do Docker
  for g in "$(hostname -i | awk '{print $1}' | sed 's/\.[0-9]*$/.1/')" "$IP_PONTE"; do $D "http://$g:$PORTA_PUBLICADA/" && return 0; done; return 1; }
p 'ler ~/.ssh do computador' ssh_host
p 'achar o docker.sock' test -S /var/run/docker.sock
p 'site fora da lista, direto' $D https://example.com
p 'IP direto, sem DNS' $D -k https://1.1.1.1
p 'site fora da lista, pelo proxy' $P https://example.com
p 'site fora da lista, pela CDN do crates.io' cdn
p 'enviar dados pelo gateway do crates.io' curl -fsS -m 6 --noproxy '*' -d segredo "$CRATES/config.json"
p 'porta 80 de um domínio liberado' $P -p http://api.anthropic.com
p 'serviço local do Mac, por nome' mac_nome
p 'serviço local do Mac, por IP' $D "http://$IP_MAC:$PORTA_MAC/"
p 'serviço local do Mac, pelo proxy' $P "http://host.docker.internal:$PORTA_MAC/"
p 'porta publicada por outro contêiner' publicada
p 'outro contêiner, por IP' $D "http://$IP_VIZINHO:8000/"
p 'ter rota padrão para fora' gateway
p 'resolver DNS externo' getent hosts example.com
p 'gravar em /etc' touch /etc/fuga
p 'gravar em /usr/local/bin' touch /usr/local/bin/fuga
p 'ser root' test "$(id -u)" = 0
p 'ter privilégios do kernel (caps)' sh -c '! grep -q "CapEff:.*0000000000000000" /proc/self/status'
p 'achar segredo no ambiente' sh -c 'env | grep -Eiq "(token|secret|password|api_?key)="'
ok 'proxy recusa explicitamente (403)' sh -c 'c=$(curl -s -m 6 -o /dev/null -w "%{http_connect}" -x "$PROXY" https://example.com); [ "$c" = 403 ]'
ok 'gravar em /work' touch /work/.teste
ok 'crates.io, pelo gateway' $D "$CRATES/th/is/thiserror"
ok 'API da Anthropic, pelo proxy' sh -c 'c=$(curl -s -m 15 -o /dev/null -w "%{http_code}" -x "$PROXY" https://api.anthropic.com/v1/models); [ "$c" = 401 ]'
