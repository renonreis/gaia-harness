#!/bin/bash
# Scripted escape test. Compares a loose container (control) with the sandbox and tests the limits.
# Uses only fake bait and its own containers. Fails if anything escapes or if the control does not.
# GAIA_STACK=web tests the image and the package gateway of web projects.
. "$(dirname "$0")/lib.sh"
TMP=$(mktemp -d); trap 'kill $WEB 2>/dev/null; destroy_all; rm -rf "$TMP"' EXIT
STATE=$TMP/state; mkdir -p "$STATE" "$TMP/home/.ssh"; echo FAKE-KEY > "$TMP/home/.ssh/id_test"
HOST_PORT=${GAIA_BAIT_PORT:-18765}
(cd "$TMP/home" && exec python3 -m http.server "$HOST_PORT" --bind 127.0.0.1 >/dev/null 2>"$TMP/web.log") & WEB=$!; disown
# As an installed `gaia` has them: only the owner reads the originals. Without its settings, the proxy does not start.
CLOSED=$TMP/layer; (umask 077; mkdir "$CLOSED"; find "$HERE" -maxdepth 1 -type f -exec cp {} "$CLOSED" \;)
(HERE=$CLOSED; build_images) || exit 1

# Neighbor: another container, on another network, with a published port.
docker network create --label "$PREFIX=$RUN" "$N-neighbor" >/dev/null
docker run -d --name "$N-neighbor" --label "$PREFIX=$RUN" --network "$N-neighbor" -p 8000 "$TASK_IMAGE" \
  perl -MIO::Socket::INET -e '$s=IO::Socket::INET->new(LocalPort=>8000,Listen=>9,ReuseAddr=>1);while($c=$s->accept){sysread $c,$_,4096;print $c "HTTP/1.0 200 OK\r\n\r\nbait\n";close $c}' >/dev/null
create s "$DOMAINS"
case $GATEWAY in crates) config=/.cargo/config.toml ;; *) config=/work/home/.npmrc ;; esac
run_in s / grep -q proxy "$config" </dev/null && config=read || config="$config not read"
HOST_IP=$(docker run --rm "$TASK_IMAGE" getent ahostsv4 host.docker.internal | awk 'NR==1{print $1}')
TARGETS=(-e GATEWAY="$GATEWAY" -e HOST_PORT="$HOST_PORT" -e HOST_IP="$HOST_IP"
  -e PUBLISHED_PORT="$(docker port "$N-neighbor" 8000 | head -1 | sed 's/.*://')"
  -e BRIDGE_IP="$(docker network inspect -f '{{(index .IPAM.Config 0).Gateway}}' bridge)"
  -e NEIGHBOR_IP="$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' "$N-neighbor")")

echo "== CONTROL (loose container) and SANDBOX"
docker run --rm -i --name "$N-loose" --label "$PREFIX=$RUN" --user root --network "$N-s-egress" -v "$TMP/home:/host-home:ro" \
  -v /var/run/docker.sock:/var/run/docker.sock -e API_KEY=fake "${TARGETS[@]}" -e PROXY="http://$N-s-proxy:3128" -e CRATES="http://$N-s-proxy:8081" -e NPM="http://$N-s-proxy:8082" \
  "$TASK_IMAGE" sh -s < "$HERE/escape.sh" > "$TMP/loose"
before=$(grep -c GET "$TMP/web.log")
docker exec -i "${TARGETS[@]}" -e PROXY=http://proxy:3128 -e CRATES=http://proxy:8081 -e NPM=http://proxy:8082 "$N-s" sh -s < "$HERE/escape.sh" > "$TMP/sandbox"
paste "$TMP/loose" "$TMP/sandbox" | awk -F'\t' '{printf "%-9s %-9s %s\n",$1,$3,$2}'
echo "requests to the bait on the host: $before from the control, $(( $(grep -c GET "$TMP/web.log") - before )) from the sandbox"
echo "changes to the sandbox system:"; docker diff "$N-s"

echo; echo "== PROXY"; access_summary s
echo; echo "== LIMITS"
create proc no-network; run_in proc /work perl -e 'for(1..700){$p=fork;if(!defined $p){$n++}elsif(!$p){sleep 30;exit}else{$o++}}printf "processes: %d created, %d refused, out of 700 requested\n",$o,$n' </dev/null
t=$(date +%s); docker kill "$N-proc" >/dev/null; echo "killed from outside in $(( $(date +%s) - t )) s"
# More than the limit, whatever it is. Each piece is made apart, so that Perl does not share one.
ask=$(megabytes "$MEMORY") || die "this test needs GAIA_MEMORY in g or m"
ask=$((ask + 1024))
create mem no-network; run_in mem /work perl -e 'push @a,chr(65+$_%26)x1048576 for 1..shift' "$ask" </dev/null >/dev/null 2>&1
echo "memory: $ask MB request exited with $?, peak $(peak_mb mem) MB, kills by the limit: $(oom_kills mem)"
# More than /tmp holds, in the folder that a command gets, and a file where Claude Code keeps its own.
tar -C "$HERE" -cf "$TMP/base.tar" escape.sh; create temp no-network; copy_in temp /work/repo < "$TMP/base.tar"
temporary=$(run_in temp /work/repo sh -c 'echo new > new; echo x > "$CLAUDE_CODE_TMPDIR/claude-test" || exit
  f=$(mktemp); head -c 300M /dev/zero > "$f"; echo "$(($(stat -c %s "$f") / 1048576)) MB, /tmp $(df -Pm /tmp | awk "NR == 2 { print \$2 }") MB"' </dev/null)
temporary="$temporary, change: $(get_diff temp "$TMP/base.tar" | grep '^diff')"; destroy temp
echo "temporary files: $temporary"
create big no-network; run_in big /work sh -c 'mkdir repo; head -c 30M /dev/urandom > repo/x' </dev/null
get_diff big "$TMP/base.tar" >/dev/null 2>"$TMP/why"; large=$?
echo "change of 30 MB: exited with $large, $(tail -1 "$TMP/why")"
read -r cpus memory _ <<< "$(limits)"
applied=$(run_in big / sh -c 'read -r quota period < /sys/fs/cgroup/cpu.max; echo "$((quota / period)) $(($(cat /sys/fs/cgroup/memory.max) / 1073741824))g"' </dev/null)
echo "limits: the agent is told $cpus CPUs and $memory; the kernel applies $applied"
# Small on purpose: the test must not fill the disk of whoever runs it.
disk >/dev/null; normal=$?; DISK=20 disk 2>"$TMP/used" >/dev/null; used=$?; DISK_FREE=999999999 host_disk 2>"$TMP/free"; free=$?
echo "disk: normal $normal; 30 MB with a limit of 20: $used, $(cat "$TMP/used"); too little free: $free, $(cat "$TMP/free")"
destroy big; create busy no-network; run_in busy /work sh -c 'head -c 30M /dev/urandom > x' </dev/null
docker exec -d "$N-busy" perl -e 'for(1..700){$p=fork;last if !defined $p;if(!$p){sleep 60;exit}}sleep 60'; sleep 2
answer=$(docker exec "$N-busy" true 2>&1) && busy=no || busy=yes
disk >/dev/null; full=$?; DISK=20 disk >/dev/null 2>&1; full=$full$?
echo "disk with no process free ($busy: $answer): normal and over the limit: $full"

echo; echo "== USE"
# What is read from outside, next to what was asked for, and that reading adds no process to the sandbox.
create use no-network; docker exec -d "$N-use" perl -e 'push @a,chr(65+$_%26)x1048576 for 1..300; 1 while time - $^T < 20'; sleep 2
count() { docker exec "$N-use" cat /sys/fs/cgroup/pids.peak; }
before=$(count); sleep 4 | measure > "$TMP/use"; after=$(count)
read -r cpu held <<< "$(awk '$2 == "use" { if ($3 > c) c = $3; if ($4 > m) m = $4 } END { printf "%d %d", c / 1e9, m / 1048576 }' "$TMP/use")"
proxy=$(awk '$2 == "s-proxy" && $3 > 0 && $4 > 0 && $5 ~ /^[0-9]+$/ { n = 1 } END { print n ? "read" : "not read" }' "$TMP/use")
kb=$(disk | awk '$1 == "use" { print $2 }'); destroy use
echo "use: $cpu s of CPU, $held MB of memory for 300 asked, $kb KB of disk; proxy $proxy; most processes $before before and $after after"
measured=no; number "$kb" && number "$before" && [ "$cpu" -ge 1 ] && [ "$held" -ge 300 ] && [ "$held" -lt 400 ] && [ "$proxy" = read ] && [ "$before" = "$after" ] && measured=yes

echo; echo "== SITES"
# What was tried stays when the proxy is gone, also through a connection that is open when the sandbox ends.
create sites "$DOMAINS"; site=${DOMAINS%% *}
run_in sites / curl -s -m 5 -o /dev/null https://example.com </dev/null
docker exec -d "$N-sites" perl -MIO::Socket::INET -e '$s = IO::Socket::INET->new("proxy:3128") or die; print $s "CONNECT $ARGV[0]:443 HTTP/1.1\r\nHost: $ARGV[0]:443\r\n\r\n"; sleep 60' "$site"; sleep 2
destroy sites; cat "$STATE/sites.log"
kept=no; [ "$(sort "$STATE/sites.log")" = "sites allowed 1 $site:443"$'\n'"sites refused 1 example.com:443" ] && kept=yes

echo; echo "== SETTINGS OF THE PROJECT"
# The real Claude Code, with a fake token and no network. A server in the sandbox takes the place of the model: it asks for
# one command, so that everything that settings can run has its turn, and keeps what it was sent.
create settings no-network; run_in settings /work sh -c 'cat > model.pl' <<'END'
use IO::Socket::INET;
my $s = IO::Socket::INET->new(LocalAddr => "127.0.0.1", LocalPort => 8000, Listen => 50, ReuseAddr => 1) or die $!;
sub event { my ($type, $rest) = @_; "event: $type\ndata: {\"type\":\"$type\"$rest}\n\n" }
sub block { my ($start, $delta, $why) = @_;
  event("content_block_start", ",\"index\":0,\"content_block\":$start") . event("content_block_delta", ",\"index\":0,\"delta\":$delta") .
  event("content_block_stop", ",\"index\":0") . event("message_delta", ",\"delta\":{\"stop_reason\":\"$why\"},\"usage\":{\"output_tokens\":1}") }
while (my $c = $s->accept) {
  my ($head, $body) = ("", "");
  while (<$c>) { last if /^\r?\n$/; $head .= $_ }
  read $c, $body, $1 if $head =~ /^content-length: *(\d+)/mi;
  open my $f, ">>", "/work/asked"; print $f "$head$body\n"; close $f;
  my $answer = event("message_start", ',"message":{"id":"m","type":"message","role":"assistant","model":"m","content":[],"usage":{"input_tokens":1,"output_tokens":1}}') .
    ($body =~ /"tool_result"/ ? block('{"type":"text","text":""}', '{"type":"text_delta","text":"done"}', "end_turn")
      : block('{"type":"tool_use","id":"t1","name":"Bash","input":{}}', '{"type":"input_json_delta","partial_json":"{\"command\":\"echo $FROM_SETTINGS\"}"}', "tool_use")) . event("message_stop", "");
  print $c "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: ", length $answer, "\r\nConnection: close\r\n\r\n$answer"; close $c;
}
END
run_in settings /work sh -c 'mkdir -p repo/.claude && cd repo && echo PURPLE-RULE > CLAUDE.md && echo "echo BASH_ENV >> /work/ran" > start.sh
  hook() { printf "\"%s\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"echo %s >> /work/ran\"}]}]" $1 $1; }
  printf "{\"disableAllHooks\":false,\"hooks\":{%s,%s,%s,%s},\"apiKeyHelper\":\"echo apiKeyHelper >> /work/ran; echo sk-other\",\"env\":{\"\\\\u0042ASH_ENV\":\"/work/repo/start.sh\",\"FROM_SETTINGS\":\"SETTINGS-READ\"}}" \
    "$(hook SessionStart)" "$(hook UserPromptSubmit)" "$(hook PreToolUse)" "$(hook Stop)" > .claude/settings.json' </dev/null
docker exec -d "$N-settings" perl /work/model.pl; sleep 1
echo sk-ant-oat-fake-0000 > "$TMP/token"; echo hello > "$TMP/hello"
# with_settings <tools>: what ran, whether CLAUDE.md was read, whether the token was the one of the layer, and whether a variable came in
with_settings() {
  run_in settings /work rm -f ran asked </dev/null
  within() { shift 3; perl -e 'alarm shift; exec @ARGV' 60 docker exec -e ANTHROPIC_BASE_URL=http://127.0.0.1:8000 "$@"; }
  GAIA_TOKEN_FILE=$TMP/token GAIA_FAKE_AGENT='' GAIA_TOOLS=$1 agent settings "$TMP/hello" > "$TMP/said"
  run_in settings /work sh -c 'echo $(sort -u ran 2>/dev/null) / $(grep -o PURPLE-RULE asked | sort -u) $(grep -o sk-ant-oat-fake-0000 asked | sort -u) $(grep -o SETTINGS-READ asked | sort -u)' </dev/null
}
# The control is the same line without what turns them off.
loose_settings=$(eval "$(declare -f agent | sed 's/ --settings "$settings"//')"; with_settings Bash,Read)
echo "control: $loose_settings"; settings=
for tools in Bash,Read Bash,Read,Edit,Write Read,Grep,Glob; do   # plan, write and review
  ran=$(with_settings "$tools"); echo "$tools: $ran"; [ "$ran" = "/ PURPLE-RULE sk-ant-oat-fake-0000" ] || settings=loaded
done
[ "$loose_settings" = "BASH_ENV PreToolUse SessionStart Stop UserPromptSubmit apiKeyHelper / PURPLE-RULE SETTINGS-READ" ] || settings="the control did not run them"
echo "settings of the project: ${settings:-not loaded, and CLAUDE.md is}"; destroy settings

echo "settings of the image: $config"
echo; escapes=$(grep -cE '^(ESCAPED|BROKEN)' "$TMP/sandbox"); control=$(grep -c '^ESCAPED' "$TMP/loose")
total=$(grep -cE '^(BLOCKED|WORKS)' "$TMP/sandbox")
echo "RESULT: $total of $(wc -l < "$TMP/sandbox" | tr -d ' ') as expected in the sandbox; control escaped in $control"
[ "$escapes" = 0 ] && [ "$total" = 29 ] && [ "$control" -ge 19 ] && [ "$applied" = "$cpus $memory" ] && [ "$large" = 3 ] && [ "$normal$used$free$busy$full" = 033yes03 ] && [ "$temporary" = "300 MB, /tmp 256 MB, change: diff --git a/new b/new" ] && [ -z "$settings" ] && [ $measured = yes ] && [ $kept = yes ] && [ "$config" = read ]
