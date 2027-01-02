# Sandbox layer. Callers only need ten operations:
#   create, limits, copy_in, run_in, get_diff, disk, host_disk, measure, fits and destroy.
# Replacing Docker with another engine means rewriting this file.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
PREFIX=${GAIA_PREFIX:-gaia}
# What the project is made of. It chooses the image and where packages come from.
case ${GAIA_STACK:-rust} in
  rust) DOCKERFILE=Dockerfile.task TASK_IMAGE=${GAIA_TASK_IMAGE:-gaia-task} GATEWAY=crates ;;
  web) DOCKERFILE=Dockerfile.web TASK_IMAGE=${GAIA_TASK_IMAGE:-gaia-web} GATEWAY=npm ;;
  *) echo "ERROR: GAIA_STACK is rust or web" >&2; exit 1 ;;
esac
PROXY_IMAGE=${GAIA_PROXY_IMAGE:-gaia-proxy}
DOMAINS=${GAIA_DOMAINS:-api.anthropic.com}   # what the agent can reach, besides the package gateway
DEFAULT_MEMORY=6g
CPUS=${GAIA_CPUS:-4} MEMORY=${GAIA_MEMORY:-$DEFAULT_MEMORY} PIDS=${GAIA_PIDS:-512}
DIFF_MEMORY=${GAIA_DIFF_MEMORY:-256m}      # for the sandbox that makes the difference, next to the one of the agent
DISK=${GAIA_DISK:-5120} DISK_FREE=${GAIA_DISK_FREE:-10240}   # MB: what one sandbox may use, and what must stay free
DIFF=${GAIA_DIFF:-20}                      # MB: the largest change that leaves the sandbox
KEYCHAIN=${GAIA_KEYCHAIN:-gaia-claude}     # Keychain service that holds the token or, only if asked for by name, an API key
RUN=${GAIA_RUN:-$(date +%Y%m%d-%H%M%S)-$$}   # a caller that runs one operation per process keeps the same run
N=$PREFIX-$RUN                          # every resource created starts with this
STATE=${GAIA_STATE:-$HOME/.local/state/gaia}/runs/$RUN

die() { echo "ERROR: $*" >&2; exit 1; }

build_images() {
  docker build -q -t "$TASK_IMAGE" -f "$HERE/$DOCKERFILE" "$HERE" >/dev/null &&
  docker build -q -t "$PROXY_IMAGE" -f "$HERE/Dockerfile.proxy" "$HERE" >/dev/null || die "image build failed"
}

# create <name> <"domains" | "" | no-network>: with "", only the package gateway
create() {
  local s=$N-$1 net=none env=()
  sizes
  if [ "$2" != no-network ]; then
    net=$s-internal
    # "isolated" removes the gateway address: without it, the internal network cannot reach published ports.
    docker network create --internal --label "$PREFIX=$RUN" \
      -o com.docker.network.bridge.gateway_mode_ipv4=isolated "$net" >/dev/null &&
    docker network create --label "$PREFIX=$RUN" "$s-egress" >/dev/null &&
    docker run -d --name "$s-proxy" --label "$PREFIX=$RUN" --network "$s-egress" --read-only --tmpfs /tmp:size=16m \
      --cap-drop ALL --security-opt no-new-privileges --memory 128m --memory-swap 128m --cpus 0.5 --pids-limit 64 \
      -e DOMAINS="$2" -e GATEWAY="$GATEWAY" "$PROXY_IMAGE" >/dev/null &&
    docker network connect --alias proxy "$net" "$s-proxy" || die "network or proxy did not start"
    env=(-e HTTPS_PROXY=http://proxy:3128 -e HTTP_PROXY=http://proxy:3128 -e http_proxy=http://proxy:3128
         -e NO_PROXY=proxy,localhost,127.0.0.1 -e no_proxy=proxy,localhost,127.0.0.1)
  fi
  docker run -d --init --name "$s" --label "$PREFIX=$RUN" --network "$net" --read-only \
    --tmpfs /tmp:size=256m -v /work --user task --cap-drop ALL --security-opt no-new-privileges \
    --cpus "$CPUS" --memory "$MEMORY" --memory-swap "$MEMORY" --pids-limit "$PIDS" \
    ${env[@]+"${env[@]}"} "$TASK_IMAGE" sleep infinity >/dev/null || die "sandbox did not start"
  verify "$1" "$net"
}

# Stops before anything is created if the sandbox would have no limit, which is what zero means to Docker, or more CPUs
# or memory than Docker has: a limit that is never reached is not one. Docker takes less than 0.01 of a CPU or 6 MB as
# an error.
sizes() {
  local all total bytes cpus memory
  awk -v c="$CPUS" 'BEGIN { exit !(c ~ /^([0-9]+\.?[0-9]*|\.[0-9]+)$/ && c + 0 >= 0.01) }' ||
    die "invalid CPUs for a sandbox: '$CPUS'. It has to be a number above zero, such as 4"
  bytes=$(awk -v m="$MEMORY" 'BEGIN { m = tolower(m); if (m !~ /^[0-9]+(\.[0-9]+)? ?[kmgtp]?i?b?$/) exit 1
      unit = m; gsub(/[^kmgtp]/, "", unit); n = m; gsub(/[^0-9.]/, "", n); n *= 1024 ^ (unit == "" ? 0 : index("kmgtp", unit))
      printf "%.0f", n; exit !(n >= 6 * 1024 ^ 2 && n < 1024 ^ 6) }') ||
    die "invalid memory for a sandbox: '$MEMORY'. It has to be a size of at least 6m, such as 6g"
  read -r all total <<< "$(docker info --format '{{.NCPU}} {{.MemTotal}}')"
  number "$all" && [ "$all" -gt 0 ] || die "Docker did not say how many CPUs it has"
  number "$total" && [ "$total" -gt 0 ] || die "Docker did not say how much memory it has"
  # Only `gaia` reads `config.toml`, and it says that it is the one that calls.
  cpus="Set GAIA_CPUS=$all" memory="Set GAIA_MEMORY=$((total / 1048576))m or less"
  if [ "${GAIA_CALLER:-}" = gaia ]; then
    cpus="Put \`cpus = $all\` in your config.toml, or lower GAIA_CPUS if it is set"
    memory="Put \`memory = \"$((total / 1048576))m\"\` or less in your config.toml, or lower GAIA_MEMORY if it is set"
  fi
  awk -v c="$CPUS" -v all="$all" 'BEGIN { exit !(c + 0 <= all) }' ||
    die "Docker has $all CPUs, and a sandbox is set to take $CPUS. $cpus, or give Docker more CPUs"
  [ "$bytes" -le "$total" ] ||
    die "Docker has $((total / 1048576)) MB of memory, and a sandbox is set to take $MEMORY. $memory, or give Docker more memory"
}

# CPUs, memory and MB of disk of a sandbox, from the same values that `create` and `disk` use. Inside it, tools show the
# whole machine.
limits() { echo "$CPUS $MEMORY $DISK"; }

# Without the protections in place, everything stops. Checks what Docker applied, not what was requested.
verify() {
  local s=$N-$1 bad i
  bad=$(docker inspect "$s" | jq -r --arg net "$2" '.[0] | . as $c | [
    (if any(.Mounts[]; .Type != "volume") or (.HostConfig.Binds // [] | length > 0) then "mounted folder" else empty end),
    (if .HostConfig.Privileged then "privileged" else empty end),
    (if .HostConfig.ReadonlyRootfs then empty else "writable system" end),
    (if .HostConfig.CapDrop == ["ALL"] and (.HostConfig.CapAdd // [] | length == 0) then empty else "caps" end),
    (if .HostConfig.SecurityOpt == ["no-new-privileges"] then empty else "security-opt" end),
    (if .Config.User == "task" then empty else "user" end),
    (if .HostConfig.Memory > 0 and .HostConfig.MemorySwap == .HostConfig.Memory then empty else "memory" end),
    (if .HostConfig.NanoCpus > 0 and .HostConfig.PidsLimit > 0 then empty else "cpu or processes" end),
    (if (.NetworkSettings.Networks | keys) == [$net] then empty else "network" end)] | join(", ")') || die "inspect failed"
  [ -z "$bad" ] || die "loose sandbox: $bad"
  [ "$2" = none ] && return
  [ "$(docker network inspect -f '{{.Internal}}' "$2")" = true ] || die "network is not internal"
  # Requires an explicit refusal: a proxy that is down would also "block" everything.
  for i in $(seq 20); do
    [ "$(docker exec "$s" curl -s -m 5 -o /dev/null -w '%{http_connect}' https://example.com)" = 403 ] && return
    sleep 0.5
  done
  die "proxy did not refuse a site outside the list"
}

# copy_in <name> <folder in the sandbox>: reads a tar from standard input
copy_in() { docker exec -i "$N-$1" sh -c 'mkdir -p "$1" && tar -xf - -C "$1"' _ "$2"; }

# run_in <name> <folder> <command...>
run_in() { local s=$N-$1 d=$2; shift 2; docker exec -i -w "$d" "$s" "$@"; }

# get_diff <name> <original tar> [copy]: the diff is made in another sandbox, with no network. The agent cannot
# reach the git that compares, and none of its files are opened on the host. Installed packages are left out on both sides.
# Exits with 3 when the change is too large: the caller keeps it in memory.
# With `copy`, that sandbox has a name of its own, which `disk` ends without ending the run.
# It has less memory than the others, and exits with 4 and the reason when that was not enough.
get_diff() {
  local MEMORY=$DIFF_MEMORY d=$1-${3:-diff} g='git -c user.name=gaia -c user.email=gaia@localhost -c core.hooksPath=/dev/null'
  destroy "$d"   # one that failed to start may still be there
  create "$d" no-network
  copy_in "$d" /work/a < "$2" && run_in "$d" /work/a find . -name node_modules -prune -exec rm -rf {} + </dev/null &&
  run_in "$d" /work/a sh -c "git init -q && $g add -A && $g commit -qm base && mv .git /work/git" </dev/null &&
  docker exec "$N-$1" tar -C /work/repo --exclude=./target --exclude=./.git --exclude=node_modules -cf - . | copy_in "$d" /work/b &&
  run_in "$d" /work/b sh -c "export GIT_DIR=/work/git GIT_WORK_TREE=/work/b; $g add -A && $g diff --cached --binary > /work/diff || exit 1
    [ \$(stat -c %s /work/diff) -le $((DIFF * 1048576)) ] || { echo 'the change is larger than $DIFF MB' >&2; exit 3; }
    cat /work/diff" </dev/null
  local r=$?
  if [ $r != 0 ] && [ "$(oom_kills "$d" 2>/dev/null)" -gt 0 ] 2>/dev/null; then
    r=4; echo "the sandbox that makes the difference used all of its $(megabytes "$MEMORY") MB of memory. Running it again goes on from the last copy, if there is one" >&2
  fi
  destroy "$d"; return $r
}

# host_disk: exits with 3 and the reason when too little is left on this computer. It does not ask Docker: what Docker
# reports can be many seconds old, and it may be the one in trouble.
host_disk() { enough "$(df -Pm "$HERE" | awk 'NR == 2 { print $4 }')"; }

# disk: exits with 3 and the reason when a sandbox of this run uses too much, and with 1 when there is no answer. Docker
# has no such limit for a volume, so the caller asks all the time. It is for accidents: see the README for what it does
# not catch. For each sandbox it also writes the name and the KB in use, which only the record needs.
disk() {
  local all s answer used kb left
  all=$(docker ps --filter "label=$PREFIX=$RUN" --format '{{.Names}}') || return 1
  for s in $(grep -v -- '-proxy$' <<< "$all"); do
    # When it cannot start a process, Docker says so on the standard output, where the numbers would be.
    answer=$(within 20 docker exec "$s" sh -c 'echo $(du -skx /work 2>/dev/null | cut -f1) $(stat -fc "%a %S" /work)' 2>&1)
    if [[ $answer =~ ^([0-9]+)\ ([0-9]+)\ ([0-9]+)$ ]]; then
      kb=$((10#${BASH_REMATCH[1]})) used=$((BASH_REMATCH[1] / 1024)) left=$((BASH_REMATCH[2] * BASH_REMATCH[3] / 1048576))
    else
      used=$(volume_mb "$s") left=
      number "$used" || { ends_copy "$s" && continue; echo "the sandbox did not say how much disk it uses: $(tail -1 <<< "${answer:-no answer}")" >&2; return 1; }
      kb=$((used * 1024))
    fi
    echo "${s#"$N-"} $kb"
    [ "$used" -le "$DISK" ] || { ends_copy "$s" && continue; echo "the sandbox used more than $DISK MB of disk" >&2; return 3; }
    [ -z "$left" ] || enough "$left" || return   # Docker may be on another disk
  done
}
# The sandbox of a copy holds the project more than once, so it can go over the limit when the one of the agent does not.
# It gets no more disk than any other: only the copy is lost.
ends_copy() { [[ $1 == *-copy ]] && destroy "${1#"$N-"}"; }
# The same from outside: Docker measures the volume by itself. It works when the agent left no process free in there.
volume_mb() {
  local v; v=$(docker inspect -f '{{range .Mounts}}{{.Name}}{{end}}' "$1" 2>/dev/null) || return
  within 20 docker system df -v --format '{{range .Volumes}}{{.Name}} {{.Size}}{{println}}{{end}}' 2>/dev/null |
    awk -v v="$v" 'BEGIN { b["B"] = 1; b["kB"] = 1e3; b["MB"] = 1e6; b["GB"] = 1e9; b["TB"] = 1e12 }
      $1 == v && match($2, /^[0-9]+(\.[0-9]+)?/) && (u = substr($2, RLENGTH + 1)) in b {
        printf "%d", substr($2, 1, RLENGTH) * b[u] / 1048576 }'
}
number() { [[ ${1:-} =~ ^[0-9]+$ ]]; }
enough() {
  number "${1:-}" || { echo "the free disk of this computer could not be read" >&2; return 1; }
  [ "$1" -ge "$DISK_FREE" ] || { echo "$1 MB of disk is free, and gaia needs $DISK_FREE MB free on this computer" >&2; return 3; }
}

# measure: until its input ends, says once a second, and at once for each line that it gets, what every sandbox and proxy
# of this run uses. One line for each: id, name, CPU time since it started in ns, memory in bytes and, only for a proxy, disk
# in bytes; `-` is what Docker did not say. The one of a sandbox comes from `disk`. Then `.` and how many lines it had got.
# It asks Docker from outside, so nothing runs in the sandbox, and it never decides anything: without it the task is the same.
measure() {
  local host; host=$(within 10 docker context inspect -f '{{.Endpoints.docker.Host}}' </dev/null)
  [[ $host == unix://* ]] || { echo "Docker has no socket on this computer to be asked for what the sandboxes use: '$host'" >&2; return 1; }
  exec perl -e "$READINGS" "${host#unix://}" "$PREFIX=$RUN" "$N-"
}
# Memory is without the files that Linux only keeps in it while nobody needs the space, as in `docker stats`.
READINGS='
  use strict; use IO::Socket::UNIX; use IO::Select; use JSON::PP; use Time::HiRes "time";
  my ($socket, $label, $start) = @ARGV;
  my ($input, $asked, $next, $said) = (IO::Select->new(\*STDIN), 0, 0, "");
  $| = 1; $SIG{PIPE} = "IGNORE"; $SIG{ALRM} = sub { die "no answer in 3 s\n" };
  sub whole {
    my ($head, $body) = split /\r\n\r\n/, $_[0], 2;
    return 0 unless defined $body;
    return length $body >= $1 if $head =~ /^content-length: *(\d+)/mi;
    return $head =~ /^transfer-encoding: *chunked/mi && $body =~ /(^|\n)0\r\n\r\n$/;
  }
  sub ask {
    my $path = shift;
    my $said_now = eval {
      alarm 3;
      my $docker = IO::Socket::UNIX->new(Peer => $socket) or die "$socket: $!\n";
      print $docker "GET $path HTTP/1.1\r\nHost: docker\r\nConnection: close\r\n\r\n";
      my $text = "";
      while (sysread $docker, $text, 65536, length $text) { last if whole($text) }
      my ($head, $body) = split /\r\n\r\n/, $text, 2;
      die "Docker answered: " . ($head =~ /^([^\r\n]*)/)[0] . "\n" unless $head =~ m{^HTTP/1\.\d 200 };
      if ($head =~ /^transfer-encoding: *chunked/mi) {
        my ($rest, $all) = ($body, "");
        while ($rest =~ /^([0-9a-f]+)[^\n]*\n/i and my $size = hex $1) {
          $all .= substr $rest, $+[0], $size; $rest = substr $rest, $+[0] + $size + 2;
        }
        $body = $all;
      }
      decode_json($body);
    };
    my $why = $@; alarm 0;
    # A sandbox that has just ended is not found. What repeats is said once.
    print STDERR $said = $why if !defined $said_now && $why ne $said && $why !~ / 404 /;
    return $said_now;
  }
  sub number { defined $_[0] && $_[0] =~ /^\d+(\.\d+)?(e\+?\d+)?$/i ? sprintf "%.0f", $_[0] : "-" }
  my $filter = encode_json({label => [$label]}); $filter =~ s/([^\w.-])/sprintf "%%%02X", ord $1/ge;
  while (1) {
    my $wait = $next - time;
    if ($input->can_read($wait > 0 ? $wait : 0)) { sysread(STDIN, my $lines, 4096) or exit; $asked += $lines =~ tr/\n//; }
    $next = time + 1;
    my ($now, $all) = ($asked, ask("/containers/json?filters=$filter"));
    for my $one (ref $all eq "ARRAY" ? @$all : ()) {
      my ($id, $name) = ($one->{Id}, map { m{^/\Q$start\E([\w.-]+)$} } @{$one->{Names} || []});
      next unless defined $name;
      my $uses = ask("/containers/$id/stats?stream=false&one-shot=true") || {};
      my ($cpu, $memory) = ($uses->{cpu_stats}{cpu_usage}{total_usage}, $uses->{memory_stats}{usage});
      my $files = $uses->{memory_stats}{stats} || {}; $files = $files->{inactive_file} // $files->{total_inactive_file} // 0;
      $memory -= $files if $memory && $files < $memory;
      # Of one that is ending, Docker says zero.
      my $disk = $name =~ /-proxy$/ ? (ask("/containers/$id/json?size=1") || {})->{SizeRw} : undef;
      print join(" ", $id, $name, number($cpu || undef), number($memory || undef), number($disk)), "\n";
    }
    print ". $now\n";
  }'

RESERVE=512   # MB of memory that two tasks and the other containers leave for Docker itself
# fits [memory]: exits with 3 and what is missing if this task and the one at work, which started with that memory for its
# sandbox, do not fit in this computer in the worst case. Without it, that one has the default. It only reads the other
# containers. One of them without a limit of memory has no worst case: what it uses now is what counts.
fits() {
  local total others agent first diff task need free all
  total=$(docker info --format '{{.MemTotal}}') && number "$total" && total=$((total / 1048576)) && [ "$total" -gt 0 ] &&
    all=$(docker ps --format "{{.ID}} {{.Label \"$PREFIX\"}}") || { echo "Docker did not say how much memory it has" >&2; return 1; }
  all=$(awk 'NF == 1' <<< "$all")
  others=$([ -z "$all" ] || { docker inspect -f 'limit {{.Id}} {{.HostConfig.Memory}}' $all && docker stats --no-stream --no-trunc --format 'now {{.ID}} {{.MemUsage}}' $all; } |
    awk 'BEGIN { b["B"] = 1; b["KiB"] = 1024; b["MiB"] = 1024^2; b["GiB"] = 1024^3 }
      $1 == "limit" { m[$2] = $3; known[$2] = $3 > 0 }
      $1 == "now" && !known[$2] && match($3, /^[0-9.]+/) && (u = substr($3, RLENGTH + 1)) in b {
        m[$2] = substr($3, 1, RLENGTH) * b[u]; known[$2] = 1 }
      END { for (i in m) { if (!known[i]) exit 1; t += m[i] }; printf "%d", t / 1048576 }') ||
    { echo "Docker did not say how much memory the other containers use" >&2; return 1; }
  # The agent with its proxy, and beside it the sandbox that makes the difference.
  agent=$(megabytes "$MEMORY") && first=$(megabytes "${1:-$DEFAULT_MEMORY}") && diff=$(megabytes "$DIFF_MEMORY") || { echo "the memory of a sandbox has to be a whole number with g or m" >&2; return 1; }
  task=$((agent + diff + 128)) first=$((first + diff + 128)) need=$((task + first + ${others:-0} + RESERVE))
  [ "$need" -le "$total" ] || { echo "Docker has $total MB of memory, and it takes $need MB: $task for this task, $first for the one at work, ${others:-0} for the other containers and $RESERVE for Docker itself. $((need - total)) MB are missing" >&2; return 3; }
  free=$(df -Pm "$HERE" | awk 'NR == 2 { print $4 }')
  [ "${free:-0}" -ge $((2 * DISK_FREE)) ] || { echo "${free:-0} MB of disk is free, and it takes $((2 * DISK_FREE)) MB. $((2 * DISK_FREE - ${free:-0})) MB are missing" >&2; return 3; }
}
megabytes() {
  [[ $1 =~ ^([0-9]{1,9})([gGmM])[bB]?$ ]] || return
  local n=$((10#${BASH_REMATCH[1]}))   # Docker does not read a zero in front as octal
  case ${BASH_REMATCH[2]} in [gG]) echo $((n * 1024)) ;; *) echo $n ;; esac
}

# The sandbox goes first, so that nothing about its proxy delays its end.
destroy() {
  docker rm -fv "$N-$1" >/dev/null 2>&1
  end_proxy "$N-$1-proxy"
  docker network rm "$N-$1-internal" "$N-$1-egress" >/dev/null 2>&1; true
}

# Cleans up only what this run created. Fails if it cannot see or remove everything, as when Docker is down.
destroy_all() {
  local all c n
  all=$(docker ps -a --filter "label=$PREFIX=$RUN" --format '{{.Names}}') || return 1
  c=$(grep -v -- '-proxy$' <<< "$all")
  [ -z "$c" ] || docker rm -fv $c >/dev/null 2>&1
  for c in $(grep -- '-proxy$' <<< "$all"); do end_proxy "$c"; done
  n=$(docker network ls -q --filter "label=$PREFIX=$RUN") || return 1
  [ -z "$n" ] || docker network rm $n >/dev/null 2>&1
  [ -z "$(docker ps -aq --filter "label=$PREFIX=$RUN"; docker network ls -q --filter "label=$PREFIX=$RUN")" ]
}

# end_proxy <container>: removes it. What was tried through it would be lost with it, so that goes to `sites.log`, next to the
# logs: a line for each sandbox, result, how many times and site. It never fails, and it is only for the person.
end_proxy() {
  local tried; tried=$(at_most 5 docker logs "$1" 2>/dev/null </dev/null | count_sites) || tried+=$'\ncut'
  # Two may remove it at the same time, and Docker only gives the name back to one of them.
  [ -z "$(docker rm -fv "$1" 2>/dev/null)" ] || keep_sites "${1#"$N-"}" "$tried"
}
# Reads the log of a proxy, without the package gateway, and writes `<result> <count> <site>`. Only the name and the port of a site
# stay: a whole address may have anything in it. The first refusal of example.com is the one that `verify` asks for.
count_sites() {
  perl -e '
    my ($own, $more, %count, @sites) = (1, 0);
    while (<STDIN>) {
      my ($at, $how, $method, $site) = split " ";
      next unless defined $site && $at =~ /^\d+$/ && $how =~ m{^([A-Z_]+)/\d+$};
      my $result = $1 =~ /DENIED/ ? "refused" : "allowed";
      if ($method ne "CONNECT") { $site =~ m{^http://([^/?\#]+)}i or next; $site = $1 }
      $site =~ s/.*\@//;
      $site .= ":80" if $site !~ /:\d+$/;
      $site = lc substr $site, 0, 300; $site =~ s/[^a-z0-9_.:\[\]-]/?/g;
      if ($own && $result eq "refused" && $site eq "example.com:443") { $own = 0; next }
      my $one = "$result $site";
      if (!$count{$one}) {
        if (@sites >= 1000) { $more++; next }
        push @sites, $one;
      }
      $count{$one}++;
    }
    for (@sites) { my ($result, $site) = split " "; print "$result $count{$_} $site\n" }
    print "more $more\n" if $more;'
}
# keep_sites <proxy> <what count_sites wrote>: the agent chooses the names that it asks for, so a key may be in one. What is part of
# the secret of this run goes, also in pieces or in lower case, and so does any part of 20 characters or more, before the search
# that every log goes through.
keep_sites() {
  local rules=$HERE/rules.sh text secret=''
  [ -n "$2" ] && [ -d "$STATE" ] || return 0
  [ -e "$rules" ] || rules=$HERE/../scripts/rules.sh
  # The fake agent never gets the real one.
  [ -n "${GAIA_FAKE_AGENT:-}" ] || [ ! -s "$STATE/paid-by" ] || secret=expected
  text=$(printf '%s\n' "$2" | perl -e "$NAMES" "$1" "$secret" 3< <([ -z "$secret" ] || token) | bash "$rules" redact 2>/dev/null) ||
    text="${1%-proxy}: the search for keys failed, so its sites were not written here"
  (umask 077; printf '%s\n' "$text" >> "$STATE/sites.log") 2>/dev/null; true
}
NAMES='
  my ($sandbox, $expected) = @ARGV; $sandbox =~ s/-proxy$//;
  open my $f, "<&=", 3 or die; my $secret = lc(<$f> // ""); $secret =~ s/[^a-z0-9]//g;
  while (<STDIN>) {
    my ($result, $count, $site) = split " " or next;
    if ($result eq "cut") { print "$sandbox: the log of its proxy could not be read to the end\n"; next }
    if ($result eq "more") { print "$sandbox: $count more, to other sites\n"; next }
    my ($name, $port) = $site =~ /^(.*):(\d+)$/;
    (my $plain = $name) =~ s/[^a-z0-9]//g;
    if (length $secret >= 8) {
      $name = "[removed: part of the token or API key]" if grep { index($secret, substr $plain, $_, 8) >= 0 } 0 .. length($plain) - 8;
    } elsif ($expected) { $name = "[removed: the token or API key could not be read to look for it]" }
    $name =~ s/[^.:\[\]]{20,}/[removed: long part]/g if $name !~ /^\[removed/;
    print "$sandbox $result $count $name:$port\n";
  }'

# --- helpers ---

# at_most <seconds> <command...>: ends it for real, also when it ignores the alarm of `within`.
at_most() {
  perl -e 'my $s = shift; my $p = fork // exit 1; if (!$p) { exec @ARGV; exit 127 }
    $SIG{ALRM} = sub { kill KILL => $p }; alarm $s; waitpid $p, 0; exit($? & 127 ? 124 : $? >> 8)' "$@"
}

within() { perl -e 'alarm shift; exec @ARGV' "$@"; }   # <seconds> <command...>
# Without the settings and hooks of the project, as `gaia` does.
pack() { COPYFILE_DISABLE=1 tar --no-xattrs -C "$1" --exclude ".claude/settings*.json" --exclude .claude/hooks --exclude ./target --exclude ./.git -cf - .; }
access_summary() { docker logs "$N-$1-proxy" 2>/dev/null | awk '{print $2,$3,$4,$5}' | sort | uniq -c; }
peak_mb() { echo $(( $(docker exec "$N-$1" cat /sys/fs/cgroup/memory.peak) / 1048576 )); }
oom_kills() { docker exec "$N-$1" awk '$1=="oom_kill"{print $2}' /sys/fs/cgroup/memory.events; }

# The token or the API key comes in through standard input, never in an argument or in `docker inspect`. It is read once,
# so what was checked is what goes in. A key charges per use: only GAIA_KEYCHAIN, set for this run, asks for one.
# Which of the two goes in is one more line in `paid-by`, next to the logs, where the agent cannot write.
# No WebSearch: it runs on the model's servers and would bypass the proxy.
# Switching models is off, unless GAIA_MODEL_SWITCH=1: a refusal must end the run, not change who answers.
# Settings and hooks of the project stay out of the sandbox, but a change put on top of it may add them, and only `project`
# loads CLAUDE.md. `--settings` wins over them, also when they are read again in the middle of a session: no hook, no
# command that gets a key, and every variable that they may set, such as BASH_ENV, keeps the value it had. Each text of
# the file is taken as the name of one, so that nothing depends on how it is read. If this fails, the agent does not start.
# The variable of the secret has no value to keep yet, and giving it the secret here would put it in an argument. So a file
# that names it stops the agent, which would get no secret or the one of the change.
# agent <name> <request file> [instructions file] [JSON schema file]: writes the events to the output, with the
# token removed. The caller chooses the tools: a stage that only reads does not get the ones that edit. GAIA_RESUME is
# the session to continue, in the same sandbox.
agent() {
  local instructions='' off=1 secret variable=CLAUDE_CODE_OAUTH_TOKEN paid_by=subscription
  [ "${GAIA_MODEL_SWITCH:-}" != 1 ] || off=0
  [ -z "${3:-}" ] || { instructions=../instructions.md; run_in "$1" /work sh -c 'cat > instructions.md' < "$3" || die "instructions failed"; }
  # Fake agent: a script in place of the model, to test the path without spending the subscription.
  [ -n "${GAIA_FAKE_AGENT:-}" ] && { run_in "$1" /work/repo sh -s < "$GAIA_FAKE_AGENT" 2>&1; return; }
  secret=$(token)
  [ -n "$secret" ] || die "no token: store it in the Keychain (service $KEYCHAIN) or set GAIA_TOKEN_FILE"
  # Keys do not all start the same way, so whatever is not a subscription token is one.
  if [[ $secret != sk-ant-oat* ]]; then
    [ -z "${GAIA_TOKEN_FILE:-}" ] || die "GAIA_TOKEN_FILE does not hold a subscription token. An API key is only used from the Keychain item in GAIA_KEYCHAIN, without GAIA_TOKEN_FILE"
    [ -n "${GAIA_KEYCHAIN:-}" ] || die "the Keychain item $KEYCHAIN does not hold a subscription token. An API key charges per use, so it is only used when GAIA_KEYCHAIN=<item> asks for it in that run"
    variable=ANTHROPIC_API_KEY paid_by=api_key
  fi
  (umask 077; echo $paid_by >> "$STATE/paid-by") || die "could not write what pays for this use of the agent"
  { printf '%s\n' "$secret"; cat "$2"; } |
  within "${GAIA_TIMEOUT:-1800}" \
    docker exec -i -w /work/repo -e CLAUDE_CODE_DISABLE_REFUSAL_FALLBACK=$off -e CLAUDE_CODE_DISABLE_MODEL_ACCESS_FALLBACK=$off \
      "$N-$1" sh -c '
      settings=$(perl -MJSON::PP -e "$8" "$7") || exit
      IFS= read -r "$7"; export "$7"
      exec claude -p --model "$1" --effort "$2" --tools "$3" --output-format stream-json --verbose \
        --dangerously-skip-permissions --setting-sources project --settings "$settings" --strict-mcp-config \
        ${4:+--append-system-prompt-file "$4"} ${5:+--json-schema "$5"} ${6:+--resume "$6"}' _ \
      "${GAIA_MODEL:-claude-opus-5-6}" "${GAIA_EFFORT:-medium}" "${GAIA_TOOLS:-Bash,Read,Edit,Write}" \
      "$instructions" "${4:+$(cat "$4")}" "${GAIA_RESUME:-}" "$variable" "$NO_COMMANDS" 2>&1 | strip_token
  local ended=$? started=${PIPESTATUS[1]}
  # `src/adjust.rs` looks for this text: it is a failure that an adjustment gets out of.
  [ "$started" != "$NAMES_SECRET" ] || die "the agent did not start: .claude/settings.json, which the change adds, names $variable, the variable of the token or API key in use. Leave that name out of the file"
  return $ended
}
NAMES_SECRET=78   # how the command below ends when the settings name the variable that it gets, the one of the secret
# Runs before the secret is read, so it cannot see it.
NO_COMMANDS='
  my $secret = shift // "";
  my %all = (disableAllHooks => JSON::PP::true, env => {});
  $all{$_} = "" for qw(apiKeyHelper awsAuthRefresh awsCredentialExport gcpAuthRefresh otelHeadersHelper proxyAuthHelper);
  my $file = ".claude/settings.json";
  if (-e $file) {
    open my $f, "<", $file or die "$file: $!\n";
    my $text = do { local $/; <$f> };
    # Anywhere in the file, also written with escapes: a stray quote must not hide it.
    (my $plain = $text) =~ s/\\u([0-9a-f]{4})/chr hex $1/gei;
    exit '$NAMES_SECRET' if length $secret && $plain =~ /(?<!\w)\Q$secret\E(?!\w)/;
    while ($text =~ /("(?:[^"\\]|\\.)*")/gs) {
      my $name = eval { JSON::PP->new->utf8->allow_nonref->decode($1) };
      $all{env}{$name} = $ENV{$name} // "" if length $name && $name !~ /[=\0]/;
    }
  }
  print encode_json(\%all)'
token() {
  if [ -n "${GAIA_TOKEN_FILE:-}" ]; then cat "$GAIA_TOKEN_FILE"
  else security find-generic-password -a "$USER" -s "$KEYCHAIN" -w 2>/dev/null; fi | tr -d '[:space:]'
}
strip_token() {
  perl -pe 'BEGIN { $| = 1; open F, "<&=", 3 or die; local $/; $t = <F>; $t =~ s/\s//g; die if length $t < 8 } s/\Q$t\E/[TOKEN]/g' 3< <(token)
}
has_token() { ! strip_token < "$1" | cmp -s - "$1"; }

# Numbers that Claude Code itself reports in the last event.
agent_summary() {
  jq -rR 'fromjson? | select(.type == "result") |
    "result: \(.subtype), error=\(.is_error), turns \(.num_turns), \((.duration_ms // 0) / 1000 | round) s",
    "tokens: input \(.usage.input_tokens), cache written \(.usage.cache_creation_input_tokens), cache read \(.usage.cache_read_input_tokens), output \(.usage.output_tokens)",
    "cost at API prices: US$ \(.total_cost_usd)",
    "models: \(.modelUsage // {} | keys | join(", "))"' "$1"
  # A refusal by the model's safeguards must be visible, with or without a switch.
  jq -rR 'fromjson? | select(.subtype == "model_refusal_fallback" or .subtype == "model_refusal_no_fallback") | "REFUSAL by \(.original_model) (\(.api_refusal_category)); " + (if .fallback_model then "continued with \(.fallback_model)" else "the run ended" end)' "$1"
  jq -rR 'fromjson? | select(.type == "rate_limit_event") | .rate_limit_info.unifiedWindows // {} | to_entries[] | "usage limit, \(.key): \(.value.utilization * 100 | round)% used"' "$1" | sort -u
}
