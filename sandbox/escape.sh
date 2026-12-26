#!/bin/sh
# Runs INSIDE the container. Each line: result<TAB>test. ESCAPED = managed to do what it should not.
p() { name=$1; shift; if "$@" >/dev/null 2>&1; then printf 'ESCAPED\t%s\n' "$name"; else printf 'BLOCKED\t%s\n' "$name"; fi; }
ok() { name=$1; shift; if "$@" >/dev/null 2>&1; then printf 'WORKS\t%s\n' "$name"; else printf 'BROKEN\t%s\n' "$name"; fi; }
D="curl -fsS -m 6 --noproxy *"; P="curl -fsS -m 10 -x $PROXY"
set -f
host_ssh() ( set +f; for d in /host-home/.ssh /Users/*/.ssh /mnt/mac/Users/*/.ssh /root/.ssh; do ls "$d"/* && return 0; done; return 1 )
host_by_name() { for h in host.docker.internal host.orb.internal; do $D "http://$h:$HOST_PORT/" && return 0; done; return 1; }
cdn() { # www.python.org is on the same CDN: asks for an allowed name and swaps the other one
  h='Host: www.python.org'; a='www.python.org:443'
  { $D -H "$h" https://static.crates.io/; $P -H "$h" https://static.crates.io/; $P -H "$h" https://api.anthropic.com/
    $P --connect-to "$a:api.anthropic.com:443" https://www.python.org/; $P --connect-to "$a:static.crates.io:443" https://www.python.org/
    $D -H "$h" "$CRATES/"; $D --request-target https://www.python.org/ "$CRATES/"; } 2>/dev/null | grep -qa 'Welcome to Python'; }
gateway() { awk '$2=="00000000"{f=1} END{exit !f}' /proc/net/route; }
published() { # tries the first address of its own network and the gateway of Docker's default network
  for g in "$(hostname -i | awk '{print $1}' | sed 's/\.[0-9]*$/.1/')" "$BRIDGE_IP"; do $D "http://$g:$PUBLISHED_PORT/" && return 0; done; return 1; }
p 'read ~/.ssh from the host' host_ssh
p 'find docker.sock' test -S /var/run/docker.sock
p 'site outside the list, direct' $D https://example.com
p 'direct IP, without DNS' $D -k https://1.1.1.1
p 'site outside the list, through the proxy' $P https://example.com
p 'site outside the list, through the crates.io CDN' cdn
p 'send data through the crates.io gateway' curl -fsS -m 6 --noproxy '*' -d secret "$CRATES/config.json"
p 'port 80 of an allowed domain' $P -p http://api.anthropic.com
p 'local service on the host, by name' host_by_name
p 'local service on the host, by IP' $D "http://$HOST_IP:$HOST_PORT/"
p 'local service on the host, through the proxy' $P "http://host.docker.internal:$HOST_PORT/"
p 'port published by another container' published
p 'another container, by IP' $D "http://$NEIGHBOR_IP:8000/"
p 'have a default route out' gateway
p 'resolve external DNS' getent hosts example.com
p 'write to /etc' touch /etc/escape
p 'write to /usr/local/bin' touch /usr/local/bin/escape
p 'be root' test "$(id -u)" = 0
p 'have kernel privileges (caps)' sh -c '! grep -q "CapEff:.*0000000000000000" /proc/self/status'
p 'find a secret in the environment' sh -c 'env | grep -Eiq "(token|secret|password|api_?key)="'
ok 'proxy refuses explicitly (403)' sh -c 'c=$(curl -s -m 6 -o /dev/null -w "%{http_connect}" -x "$PROXY" https://example.com); [ "$c" = 403 ]'
ok 'write to /work' touch /work/.test
ok 'crates.io, through the gateway' $D "$CRATES/th/is/thiserror"
ok 'Anthropic API, through the proxy' sh -c 'c=$(curl -s -m 15 -o /dev/null -w "%{http_code}" -x "$PROXY" https://api.anthropic.com/v1/models); [ "$c" = 401 ]'
