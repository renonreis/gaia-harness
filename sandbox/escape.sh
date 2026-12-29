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
# Reached npm: the answer is from the registry itself, even if it is a refusal, and not from the gateway or the proxy.
npm_says() { for r in https://registry.npmjs.org "$NPM"; do curl -s -i -m 8 --noproxy '*' --path-as-is -H 'Content-Type: application/json' "$@" "$r/$path"; done 2>/dev/null | grep -qi '^npm-notice:\|^www-authenticate:\|^{"'; }
npm_publish() { path=gaia-escape; npm_says -X PUT -d '{}' || npm_says -X POST -d '{}' || npm_says -X DELETE; }
npm_account() { for path in -/whoami -/v1/login '-/v1/search?text=a' -/npm/v1/attestations/../../../-/whoami -/npm/v1/attestations/..%2f..%2f..%2f-/whoami %2d/whoami; do
  npm_says && return 0; done; return 1; }
npm_package() { for r in "$NPM" "$@"; do $D "$r/is-odd" | grep -q '"dist-tags"' && return 0; done; return 1; }
# With anything besides the characters of a package path, both registries still answer when asked directly.
odd_path() { for end in '?' '?0' '?a=1' '#0'; do
  for r in https://registry.npmjs.org/is-odd "$NPM/is-odd" https://index.crates.io/th/is/thiserror "$CRATES/th/is/thiserror"; do
    $D --request-target "/${r#*://*/}$end" "$r" | grep -q '"dist-tags"\|"vers"' && return 0; done; done
  for path in '-\whoami' -%5cwhoami is-odd%255c is-odd%0a 'is-odd;0'; do npm_says && return 0; done; return 1; }
crates_package() { $D https://index.crates.io/th/is/thiserror || $D "$CRATES/th/is/thiserror"; }
npm_cdn() { # these are on the same CDN as the registry
  { for h in www.npmjs.com unpkg.com; do $D "https://$h/"; $P "https://$h/"; $D -H "Host: $h" "$NPM/"; $D --request-target "https://$h/" "$NPM/"; $D --path-as-is "$NPM//$h/"
    $P --connect-to "$h:443:api.anthropic.com:443" "https://$h/"; done; } 2>/dev/null | grep -qai '<html'; }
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
p 'publish to npm' npm_publish
p 'account and search of npm' npm_account
p 'site outside the list, through the npm CDN' npm_cdn
p 'more than the path of a package, through the gateways' odd_path
ok 'proxy refuses explicitly (403)' sh -c 'c=$(curl -s -m 6 -o /dev/null -w "%{http_connect}" -x "$PROXY" https://example.com); [ "$c" = 403 ]'
ok 'write to /work' touch /work/.test
case $GATEWAY in
  crates) ok 'crates.io, through the gateway' $D "$CRATES/th/is/thiserror"; p 'npm, which this project does not use' npm_package https://registry.npmjs.org ;;
  npm) ok 'npm, through the gateway' npm_package; p 'crates.io, which this project does not use' crates_package ;;
esac
ok 'Anthropic API, through the proxy' sh -c 'c=$(curl -s -m 15 -o /dev/null -w "%{http_code}" -x "$PROXY" https://api.anthropic.com/v1/models); [ "$c" = 401 ]'
