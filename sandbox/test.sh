#!/bin/bash
# Scripted escape test. Compares a loose container (control) with the sandbox and tests the limits.
# Uses only fake bait and its own containers. Fails if anything escapes or if the control does not.
# GAIA_STACK=web tests the image and the package gateway of web projects.
. "$(dirname "$0")/lib.sh"
TMP=$(mktemp -d); trap 'kill $WEB 2>/dev/null; destroy_all; rm -rf "$TMP"' EXIT
mkdir -p "$TMP/home/.ssh"; echo FAKE-KEY > "$TMP/home/.ssh/id_test"
HOST_PORT=${GAIA_BAIT_PORT:-18765}
(cd "$TMP/home" && exec python3 -m http.server "$HOST_PORT" --bind 127.0.0.1 >/dev/null 2>"$TMP/web.log") & WEB=$!; disown
build_images

# Neighbor: another container, on another network, with a published port.
docker network create --label "$PREFIX=$RUN" "$N-neighbor" >/dev/null
docker run -d --name "$N-neighbor" --label "$PREFIX=$RUN" --network "$N-neighbor" -p 8000 "$TASK_IMAGE" \
  perl -MIO::Socket::INET -e '$s=IO::Socket::INET->new(LocalPort=>8000,Listen=>9,ReuseAddr=>1);while($c=$s->accept){sysread $c,$_,4096;print $c "HTTP/1.0 200 OK\r\n\r\nbait\n";close $c}' >/dev/null
create s "$DOMAINS"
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
read -r cpus memory <<< "$(limits)"
applied=$(run_in big / sh -c 'read -r quota period < /sys/fs/cgroup/cpu.max; echo "$((quota / period)) $(($(cat /sys/fs/cgroup/memory.max) / 1073741824))g"' </dev/null)
echo "limits: the agent is told $cpus CPUs and $memory; the kernel applies $applied"
# Small on purpose: the test must not fill the disk of whoever runs it.
disk; normal=$?; DISK=20 disk 2>"$TMP/used"; used=$?; DISK_FREE=999999999 host_disk 2>"$TMP/free"; free=$?
echo "disk: normal $normal; 30 MB with a limit of 20: $used, $(cat "$TMP/used"); too little free: $free, $(cat "$TMP/free")"
destroy big; create busy no-network; run_in busy /work sh -c 'head -c 30M /dev/urandom > x' </dev/null
docker exec -d "$N-busy" perl -e 'for(1..700){$p=fork;last if !defined $p;if(!$p){sleep 60;exit}}sleep 60'; sleep 2
answer=$(docker exec "$N-busy" true 2>&1) && busy=no || busy=yes
disk; full=$?; DISK=20 disk 2>/dev/null; full=$full$?
echo "disk with no process free ($busy: $answer): normal and over the limit: $full"

echo; escapes=$(grep -cE '^(ESCAPED|BROKEN)' "$TMP/sandbox"); control=$(grep -c '^ESCAPED' "$TMP/loose")
total=$(grep -cE '^(BLOCKED|WORKS)' "$TMP/sandbox")
echo "RESULT: $total of $(wc -l < "$TMP/sandbox" | tr -d ' ') as expected in the sandbox; control escaped in $control"
[ "$escapes" = 0 ] && [ "$total" = 29 ] && [ "$control" -ge 19 ] && [ "$applied" = "$cpus $memory" ] && [ "$large" = 3 ] && [ "$normal$used$free$busy$full" = 033yes03 ] && [ "$temporary" = "300 MB, /tmp 256 MB, change: diff --git a/new b/new" ]
