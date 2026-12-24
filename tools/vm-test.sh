#!/bin/bash
# The VM matrix (PRD, "Testing strategy": SSH install, agent, build, route, freeze and wake on real VMs; decision 0124),
# run by the heavy suites' workflow and by hand. It carries out specs/features/vms.feature on a fresh virtual machine
# of one supported system, made with QEMU from that system's own cloud image, saying each step as it holds.
#
#   tools/vm-test.sh build           this tree built for the release's target (musl) and published as release 0.0.1
#   tools/vm-test.sh ubuntu-24.04    a fresh Ubuntu 24.04 from install to wake (or ubuntu-26.04, or debian-13)
#
# The image comes from the system's own site, checked against the sums published beside it, and is kept in
# target/vm-test/images. The machine boots with cloud-init, which reads its settings from a server of the test's own
# (NoCloud): Weft's key for root, added as a server's owner adds it, and a key of the test's own, for reading the
# machine's logs when a step fails. A control plane with its data in memory runs here on 127.0.0.1:4785, with the
# release served on :4786 and the settings on :4787; the machine reaches them as 10.0.2.2 (QEMU's user network), and
# its SSH and HTTP are forwarded to 127.0.0.1:2285 and :8085. The machine is of this one's architecture (x86-64 or
# arm64). KVM makes it quick where /dev/kvm opens; without it the machine is emulated, and each wait is four times as
# long. WEFT_VM_TARGET builds the release for another target than this machine's (the arm64 job builds on an x86-64
# runner, as the Release workflow does), to run where that target is at home. WEFT_VM_VENDOR_DATA names a cloud-config
# file handed to the machine as a cloud's vendor data, for a network that needs settings of its own (a proxy for apt,
# say). Logs and each step's time go to target/vm-test/log/<system>. Needs qemu-system (and on arm64 its UEFI firmware,
# qemu-efi-aarch64) and qemu-img, python3, openssl, curl, ssh, ssh-keygen and ss; `build` needs cargo and the musl
# target.
set -eEuo pipefail
PART=${1:-}
case "$PART" in build | ubuntu-24.04 | ubuntu-26.04 | debian-13) ;; *)
  echo "usage: $0 build | ubuntu-24.04 | ubuntu-26.04 | debian-13" >&2
  exit 2
  ;;
esac
ROOT=$(cd "$(dirname "$0")/.." && pwd)
U=${WEFT_VM_DIR:-$ROOT/target/vm-test}
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$ROOT/target}
VERSION=0.0.1 CP=4785 WWW=4786 SEED=4787 SSH=2285 HTTP=8085 HOST=10.0.2.2
ARCH=$(uname -m)
TARGET=${WEFT_VM_TARGET:-$ARCH-unknown-linux-musl}
slow=1
OUT=$U/www/v$VERSION
LOG=$U/log/$PART
mkdir -p "$LOG"
rm -f "$LOG"/*.log

say() { echo "$(date +%s.%N | cut -c1-14) $*" | tee -a "$LOG/steps.log"; }
trap 'say "FAILED at line $LINENO: $BASH_COMMAND"' ERR
holds() { say "✓ $*"; }
fail() { say "FAILED: $*"; exit 1; }
now() { date +%s.%N; }
since() { python3 -c "import sys; print(f'{float(sys.argv[2]) - float(sys.argv[1]):.1f}')" "$1" "$(now)"; }

if [ "$PART" = build ]; then
  mkdir -p "$U"
  [ -f "$U/release.pem" ] || (umask 077 && openssl genpkey -algorithm ed25519 -out "$U/release.pem" 2> /dev/null)
  # The key's public half, raw and in hexadecimal, as the Release workflow builds it into the agent.
  PUB=$(openssl pkey -in "$U/release.pem" -pubout -outform DER | tail -c 32 | od -An -tx1 | tr -d ' \n')
  say "building this tree as release $VERSION for $TARGET"
  # jemalloc (decision 0103) is built for one page size: on arm64, 64 KiB, as the Release workflow builds it.
  if [ "$TARGET" = aarch64-unknown-linux-musl ]; then export JEMALLOC_SYS_WITH_LG_PAGE=16; fi
  # Static, as a release is, so it runs on every system whatever its C library.
  (cd "$ROOT" && WEFT_VERSION=$VERSION WEFT_RELEASE_PUBLIC_KEY=$PUB cargo build --locked -q --target "$TARGET" \
    -p weft-control-plane -p weft-agent -p weft-router -p weft-cli)
  B=$CARGO_TARGET_DIR/$TARGET/debug pack=$U/pack
  rm -rf "$U/www" "$pack" && mkdir -p "$OUT" "$pack"
  cp "$B/weft-agent" "$B/weft-router" "$pack/"
  tar --sort=name --owner=0 --group=0 --numeric-owner -C "$pack" \
    -czf "$OUT/weft-$VERSION-$TARGET.tar.gz" weft-agent weft-router
  (cd "$OUT" && sha256sum -- weft-*.tar.gz > SHA256SUMS)
  openssl pkeyutl -sign -inkey "$U/release.pem" -rawin -in "$OUT/SHA256SUMS" -out "$OUT/SHA256SUMS.sig"
  cp "$B/weft" "$B/weft-control-plane" "$U/" && rm -rf "$pack"
  say "release $VERSION published in $OUT"
  exit 0
fi

for tool in "qemu-system-$ARCH" qemu-img python3 openssl curl ssh ssh-keygen ss; do
  command -v "$tool" > /dev/null || fail "$tool is not here"
done
[ -f "$OUT/SHA256SUMS" ] || fail "no release to install: run $0 build first"
for port in $CP $WWW $SEED $SSH $HTTP; do
  if ss -ltnH "sport = :$port" | grep -q .; then fail "port $port is taken: is another VM test running?"; fi
done

# The system's own cloud image, checked against the sums its site publishes beside it.
deb=$([ "$ARCH" = aarch64 ] && echo arm64 || echo amd64)
case "$PART" in
  ubuntu-24.04) site=https://cloud-images.ubuntu.com/noble/current file=noble-server-cloudimg-$deb.img sums=SHA256SUMS ;;
  ubuntu-26.04) site=https://cloud-images.ubuntu.com/resolute/current file=resolute-server-cloudimg-$deb.img sums=SHA256SUMS ;;
  debian-13) site=https://cloud.debian.org/images/cloud/trixie/latest file=debian-13-genericcloud-$deb.qcow2 sums=SHA512SUMS ;;
esac
I=$U/images sum=$(echo "$sums" | tr 'A-Z' 'a-z' | sed 's/sums$/sum/')
mkdir -p "$I"
curl -fsSL --retry 3 "$site/$sums" -o "$I/$PART.$sums"
expected=$(awk -v name="$file" '$2 == name || $2 == "*" name { print $1 }' "$I/$PART.$sums")
[ -n "$expected" ] || fail "$site/$sums names no $file"
if [ ! -f "$I/$file" ] || [ "$($sum "$I/$file" | cut -d' ' -f1)" != "$expected" ]; then
  say "downloading $site/$file"
  curl -fsSL --retry 3 "$site/$file" -o "$I/$file.part"
  [ "$($sum "$I/$file.part" | cut -d' ' -f1)" = "$expected" ] || fail "$file does not match its sum in $sums"
  mv "$I/$file.part" "$I/$file"
fi

# The run's own folder: its token and keys, readable by this user alone.
R=$(mktemp -d "${TMPDIR:-/tmp}/weft-vm.XXXXXX")
PIDS=() installing=
on_vm() { # <command>: run on the machine as root, with the test's own key
  # A throwaway machine on this one's loopback, whose host keys cloud-init makes as it first boots: none is kept.
  ssh -i "$R/owner" -p "$SSH" -o BatchMode=yes -o ConnectTimeout=10 -o StrictHostKeyChecking=no \
    -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR root@127.0.0.1 "$@"
}
# How long each of apt's runs on the machine took, and when dpkg ran each package's triggers, as they recorded them: on
# an emulated machine they are most of an install.
apt_record() {
  on_vm 'grep -hE "^(Start-Date|Commandline|End-Date)" /var/log/apt/history.log
    grep -h " trigproc " /var/log/dpkg.log | cut -d" " -f2,4; sed -n "1p;\$p" /var/log/dpkg.log | cut -d" " -f1-4' 2>&1 |
    grep -iv token | sed 's/^/apt recorded: /' >&2
}
cleanup() {
  local status=$?
  set +e
  # What cleanup asks of a machine that may lack Weft's units fails as it may: that is not the test failing again.
  trap - ERR
  # What the install said, and how long it ran, in the run's own log: it says little unless it fails, and the logs
  # are an artifact, read after.
  if [ "$status" != 0 ] && [ -n "$installing" ]; then
    say "the install had run $(since "$installing") s"
    grep -iv token "$LOG/install.log" | tail -n 20 | sed 's/^/the install said: /' >&2
    [ ! -f "$R/owner" ] || apt_record
  fi
  if [ "$status" != 0 ] && [ -f "$R/owner" ]; then
    on_vm 'journalctl -u weft-agent -u weft-runtime -u weft-router --no-pager; tail -n 200 /var/log/cloud-init-output.log' \
      > "$LOG/server.log" 2>&1
    # What the agent, the runtime service and the router said last, in the run's own log too: the machine's logs are
    # an artifact, read after, and why a wake failed is in the router's and the service's.
    for unit in agent runtime router; do
      on_vm "journalctl -u weft-$unit --no-pager -o cat -n 40" 2>&1 | grep -iv token | sed "s/^/the $unit said: /" >&2
    done
    # What the machine was busy with: a first boot goes on after it takes SSH (cloud-init, snapd, apt's own timers), and
    # an install Weft stopped waiting for goes on too, so where it had got to shows among the busiest processes.
    on_vm 'cloud-init status --long 2>/dev/null | head -n 3; systemctl list-jobs --no-pager 2>/dev/null | head -n 12
      ps -eo pid,etime,time,args --sort=-time | head -n 15' 2>&1 | grep -iv token | sed 's/^/the server was busy with: /' >&2
    # How a wake went is in the project's own log, where the agent notes a snapshot it could not restore; and a restore
    # that has not ended shows on the server as CRIU still running, with its own log of how far it got.
    [ ! -f "$LOG/deploy-dockerfile.log" ] ||
      grep -iv token "$LOG/deploy-dockerfile.log" | tail -n 30 | sed 's/^/the Dockerfile deploy said: /' >&2
    weft logs hello --lines 30 2>&1 | grep -iv token | sed 's/^/the project logged: /' >&2
    on_vm 'ps -eo pid,etime,args | grep -E "[c]riu|[r]unc .*(restore|checkpoint)"
      find /var/lib -xdev -name restore.log -mmin -30 2>/dev/null | head -n 1 | xargs -r tail -n 15' 2>&1 |
      grep -iv token | sed 's/^/the server showed: /' >&2
  fi
  [ ! -f "$R/qemu.pid" ] || kill "$(cat "$R/qemu.pid")" 2> /dev/null
  for pid in "${PIDS[@]}"; do kill "$pid" 2> /dev/null; done
  rm -rf "$R"
}
trap cleanup EXIT
wait_for() { # <what> <seconds> <command...>: until the command succeeds (an emulated machine has longer)
  local what=$1 limit=$(($2 * slow)); local until=$(($(date +%s) + limit)); shift 2
  while [ "$(date +%s)" -lt "$until" ]; do "$@" > /dev/null 2>&1 && return 0; sleep 0.5; done
  fail "$what, not within $limit s"
}
stamped() { while IFS= read -r line; do echo "$(date +%s.%N | cut -c1-14) $line"; done; }

# The release, served as GitHub serves a release's files, and a control plane.
python3 -m http.server --bind 127.0.0.1 --directory "$U/www" "$WWW" > "$LOG/releases.log" 2>&1 &
PIDS+=($!)
openssl rand -hex 32 > "$R/token"
WEFT_TOKEN=$(cat "$R/token") WEFT_LISTEN=127.0.0.1:$CP WEFT_PUBLIC_URL=http://$HOST:$CP \
  WEFT_RELEASES_URL=http://$HOST:$WWW WEFT_RELEASE_VERSION=$VERSION WEFT_SSH_PRIVATE_ADDRESSES=1 \
  "$U/weft-control-plane" > "$LOG/control-plane.log" 2>&1 &
PIDS+=($!)
weft() { WEFT_API_URL=http://127.0.0.1:$CP WEFT_TOKEN=$(cat "$R/token") "$U/weft" "$@"; }
wait_for "the control plane answering" 60 weft servers list

# The server connected first, so its owner has Weft's key to put on it, as a cloud's user data puts a key on a server.
weft servers connect 127.0.0.1 --port "$SSH" --json > "$R/connected.json"
server=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["id"])' "$R/connected.json")
weft_key=$(sed -n "s/.*echo '\(ssh-ed25519 [^']*\)'.*/\1/p" "$R/connected.json")
[ -n "$weft_key" ] || fail "connecting $server said no key to add"
ssh-keygen -q -t ed25519 -N '' -C weft-vm-test -f "$R/owner"
mkdir -p "$R/seed"
printf 'instance-id: weft-vm-%s\nlocal-hostname: weft-vm\n' "$(date +%s)" > "$R/seed/meta-data"
cat > "$R/seed/user-data" << DATA
#cloud-config
disable_root: false
ssh_pwauth: false
ssh_authorized_keys:
  - $weft_key
  - $(cat "$R/owner.pub")
DATA
if [ -n "${WEFT_VM_VENDOR_DATA:-}" ]; then cp "$WEFT_VM_VENDOR_DATA" "$R/seed/vendor-data"; else : > "$R/seed/vendor-data"; fi
python3 -m http.server --bind 127.0.0.1 --directory "$R/seed" "$SEED" > "$LOG/seed.log" 2>&1 &
PIDS+=($!)

# The machine: the image under a disk of its own, so the image stays as its site published it.
qemu-img create -q -f qcow2 -F qcow2 -b "$I/$file" "$R/disk.qcow2" 20G
processors=2
if [ -r /dev/kvm ] && [ -w /dev/kvm ]; then accel=(-accel kvm -cpu host); else
  slow=4
  say "no KVM here: the machine is emulated, and each wait is $slow times as long"
  accel=(-accel tcg -cpu max)
  # Each of the machine's processors is a thread of QEMU's own, so an emulated machine has as many as this one, up to
  # four: what a fresh system does as it first boots (cloud-init, snapd, apt's timers) then runs beside the install.
  processors=$(nproc)
  [ "$processors" -le 4 ] || processors=4
  # An arm64 machine is a Neoverse N1, the processor of Hetzner's arm64 servers and AWS's Graviton2. QEMU's `max` has
  # every feature QEMU emulates, pointer authentication and SVE among them, which Debian's and Ubuntu's programs use
  # where they find them and which QEMU emulates at a cost; an N1 has neither. As `max`, even with QEMU's cheaper
  # signatures (pauth-impdef), Ubuntu 24.04's install ran past the control plane's 10 minutes on GitHub's arm64 runner
  # (9 December 2026); with the architected ones, Ubuntu 26.04 had not taken SSH after an hour.
  [ "$ARCH" != aarch64 ] || accel=(-accel tcg -cpu neoverse-n1)
fi
say "the machine: ${accel[*]}, $processors processors, 4 GiB"
machine=() nic=virtio-net-pci,netdev=net0
# arm64's virt machine, with the interrupt controller the host has under KVM, and UEFI, which hands the machine its
# SMBIOS serial for cloud-init. It boots from its disk, so its network card needs no option ROM: QEMU would otherwise
# look for efi-virtio.rom, which a minimal install of QEMU leaves out (ipxe-qemu is only recommended).
if [ "$ARCH" = aarch64 ]; then
  machine=(-machine virt,gic-version=max -bios /usr/share/qemu-efi-aarch64/QEMU_EFI.fd) nic=$nic,romfile=
fi
booted=$(now)
"qemu-system-$ARCH" "${machine[@]}" "${accel[@]}" -m 4096 -smp "$processors" \
  -drive "file=$R/disk.qcow2,if=virtio,format=qcow2" \
  -netdev "user,id=net0,hostfwd=tcp:127.0.0.1:$SSH-:22,hostfwd=tcp:127.0.0.1:$HTTP-:80" \
  -device "$nic" -smbios "type=1,serial=ds=nocloud;s=http://$HOST:$SEED/" \
  -display none -serial "file:$LOG/console.log" -pidfile "$R/qemu.pid" -daemonize
wait_for "the machine taking SSH" 900 on_vm true
say "$(on_vm 'sed -n "s/^PRETTY_NAME=//p" /etc/os-release' | tr -d '"') took SSH $(since "$booted") s after it booted"
holds "Given a control plane, and a fresh virtual machine of a supported system that takes Weft's key over SSH"

start=$(now) installing=$(now)
weft servers install "$server" 2>&1 | stamped > "$LOG/install.log"
installing=
holds "When Weft is installed on it over SSH"
online() { weft servers list --json | python3 -c '
import json, sys
sys.exit(0 if any(s["id"] == sys.argv[1] and s["status"] == "online" for s in json.load(sys.stdin)) else 1)' "$server"; }
wait_for "$server's agent calling in" 300 online
say "installed, its agent calling in, $(since "$start") s after the install began"
apt_record
# How the agent runs apps and builds here, in its own words: in containers, held to limits, or why not. A line begins
# with its level, set right in five places (" INFO apps run in ...").
on_vm 'journalctl -u weft-agent --no-pager -o cat | grep -E "^ *[A-Z]+ (apps|builds|Dockerfiles|frozen) "' \
  | while read -r line; do say "the agent: $line"; done || true
on_vm 'journalctl -u weft-runtime --no-pager -o cat | grep -E "^ *[A-Z]+ (weft runtime|apps|frozen|answering) "' \
  | while read -r line; do say "its runtime service: $line"; done || true
holds "Then its agent calls in"

# An app that answers with the system it runs on, and a mark it made as it started: the same mark after a wake is
# the same process, restored from its snapshot.
system=$PART
mkdir -p "$R/app"
echo 'web: python3 server.py' > "$R/app/Procfile"
cat > "$R/app/server.py" << PY
import http.server, os
started = os.urandom(8).hex()
class Answer(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        body = f"hello from $system, started {started}\n".encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/plain")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
http.server.ThreadingHTTPServer(("127.0.0.1", int(os.environ["PORT"])), Answer).serve_forever()
PY
start=$(now)
weft projects create hello --repo acme/hello > "$LOG/deploy.log"
weft deploy hello --folder "$R/app" 2>&1 | stamped >> "$LOG/deploy.log"
holds "When an app is deployed to it"
host_of() { weft --json projects get "$1" | python3 "$ROOT/tools/lib/host_from_json.py"; }
HELLO_HOST=$(host_of hello)
answers() {
  curl -fsS --noproxy '*' --max-time "${1:-$((5 * slow))}" -H "Host: $HELLO_HOST" "http://127.0.0.1:$HTTP/" |
    grep -q "hello from $system"
}
wait_for "the app answering through the router" 600 answers
say "the app answered through the router $(since "$start") s after the deploy began"
# Its process in a mount namespace of its own, in a cgroup with a memory limit: a container, held to its limits.
# `[s]erver` keeps the shell this runs in, whose command line holds the pattern, from matching it.
on_vm 'pid=$(pgrep -f "python3 [s]erver.py" | head -n 1); [ -n "$pid" ] || { echo "no app process"; exit 1; }
  [ "$(readlink /proc/$pid/ns/mnt)" != "$(readlink /proc/1/ns/mnt)" ] || { echo "the app shares the host mounts"; exit 1; }
  cgroup=$(sed -n "s/^0:://p" /proc/$pid/cgroup); max=$(cat "/sys/fs/cgroup$cgroup/memory.max")
  [ "$max" != max ] || { echo "the app has no memory limit ($cgroup)"; exit 1; }
  echo "the app (pid $pid) in a mount namespace of its own, in $cgroup, memory.max $max"' |
  while IFS= read -r line; do say "$line"; done
on_vm 'journalctl -u weft-agent --no-pager -o cat | grep -q "^ *INFO apps run in the runtime service, "' ||
  fail "the agent runs its apps in its own runtime, not in the runtime service the install set up"
holds "Then the app answers through the server's router, from a container of its own held to its limits"
mark() {
  curl -fsS --noproxy '*' --max-time "${1:-$((5 * slow))}" -H "Host: $HELLO_HOST" "http://127.0.0.1:$HTTP/" |
    sed -n 's/.*, started //p'
}
# An app with a Dockerfile, built behind buildah's wall (decision 0220) under what the system confines programs with:
# AppArmor on Ubuntu, as nothing else tries it on 24.04. A step of it reaches the internet, and leaves what it read.
mkdir -p "$R/boxed"
sed "s/hello from/boxed on/" "$R/app/server.py" > "$R/boxed/boxed.py"
cat > "$R/boxed/Dockerfile" << 'DOCKERFILE'
FROM public.ecr.aws/docker/library/python:3.13-alpine
COPY boxed.py /boxed.py
RUN wget -q -O /fetched https://registry.npmjs.org/is-number && test -s /fetched
CMD ["python3", "/boxed.py"]
DOCKERFILE
start=$(now)
weft projects create boxed --repo acme/boxed > "$LOG/deploy-dockerfile.log"
weft deploy boxed --folder "$R/boxed" 2>&1 | stamped >> "$LOG/deploy-dockerfile.log"
holds "When an app with a Dockerfile is deployed to it"
BOXED_HOST=$(host_of boxed)
boxed_answers() {
  curl -fsS --noproxy '*' --max-time $((5 * slow)) -H "Host: $BOXED_HOST" "http://127.0.0.1:$HTTP/" |
    grep -q "boxed on $system"
}
wait_for "the app built from its Dockerfile answering through the router" 600 boxed_answers
say "the app built from its Dockerfile answered through the router $(since "$start") s after the deploy began"
holds "Then the server builds its image, a step of it on the internet, and the app answers from it"

# A branch's preview, whose front page the server draws in the Chrome it uses unless told otherwise (decision 0084):
# the image is pulled, and Chrome run in a container, as on any server.
mkdir -p "$R/drawn"
echo 'web: python3 page.py' > "$R/drawn/Procfile"
sed "s/hello from/drawn on/" "$R/app/server.py" > "$R/drawn/page.py"
weft projects create drawn --repo acme/drawn > "$LOG/deploy-preview.log"
weft deploy drawn --branch look --folder "$R/drawn" 2>&1 | stamped >> "$LOG/deploy-preview.log"
holds "When a branch is deployed to it"
smoke() { # what its smoke test found: the address of its picture, or why it has none; nothing until one is known
  weft --json deployments list drawn | python3 -c '
import json, sys
d = json.load(sys.stdin)[0]
smoke = d.get("smoke") or {}
shot = smoke.get("screenshot")
print("%s /_weft/screenshots/%s.png" % (d["url"].split("//")[1].strip("/"), shot) if shot else smoke.get("note") or "")'; }
smoked() { [ -n "$(smoke)" ]; }
start=$(now)
wait_for "the preview's screenshot, or why there is none" 700 smoked
shot=$(smoke)
case "$shot" in
  *" /_weft/screenshots/"*)
    curl -fsS --noproxy '*' --max-time $((5 * slow)) -H "Host: ${shot%% *}" "http://127.0.0.1:$HTTP${shot#* }" -o "$LOG/preview.png"
    head -c 8 "$LOG/preview.png" | od -An -tx1 | grep -q '89 50 4e 47 0d 0a 1a 0a' || fail "the screenshot is not a PNG"
    say "the server drew its preview, $(wc -c < "$LOG/preview.png") bytes, $(since "$start") s after it was deployed"
    ;;
  *) fail "the server did not draw its preview: $shot" ;;
esac
holds "Then the server draws the preview's screenshot in its own Chrome, and serves it as a PNG"

before=$(mark) || fail "the app stopped answering"

weft projects update hello --freeze-production 1 > /dev/null
holds "When nobody opens the app for a minute"
state() { weft --json deployments list hello | python3 -c '
import json, sys
d = json.load(sys.stdin)
print(((d[0].get("app") or {}).get("state", "unseen")) if d else "none")'; }
frozen() { [ "$(state)" = frozen ]; }
wait_for "the app frozen" 300 frozen
on_vm '! pgrep -f "python3 [s]erver.py"' > /dev/null || fail "the app is frozen, and its process still runs"
holds "Then the app is frozen"

holds "When a visitor opens it"
# A visitor's request is held while the app wakes, and a program's is answered after 30 s that the app is still
# starting, with when to ask again (Retry-After), as a program is told to: an emulated machine can take longer than that
# to restore the app, so the visitor asks again, as told, until this step's own limit. Any other answer fails the step.
woken() { # <seconds>: the mark the app gives once it answers
  local until=$(($(date +%s) + $1)) answer status body
  while [ "$(date +%s)" -lt "$until" ]; do
    answer=$(curl -sS --noproxy '*' --max-time $((until - $(date +%s) + 1)) -w '\n%{http_code}' \
      -H "Host: $HELLO_HOST" "http://127.0.0.1:$HTTP/") || return 1
    status=${answer##*$'\n'} body=${answer%$'\n'*}
    if [ "$status" = 200 ]; then
      printf '%s\n' "$body" | sed -n 's/.*, started //p'
      return 0
    fi
    if [ "$status" != 503 ] || [[ "$body" != *"is still starting after"* ]]; then
      echo "the router answered $status: $body" >&2
      return 1
    fi
    say "the router said the app is still starting: asking again in 5 s" >&2
    sleep 5
  done
  return 1
}
start=$(now)
after=$(woken $((60 * slow))) || fail "the frozen app did not answer its visitor"
say "the frozen app woke and answered $(since "$start") s after its visitor asked"
holds "Then the app wakes and answers them"
if on_vm 'journalctl -u weft-agent --no-pager -o cat | grep -q "^ *INFO frozen apps are snapshotted with CRIU"'; then
  [ -n "$before" ] && [ "$after" = "$before" ] ||
    fail "the app was started afresh ($before, then $after), where the runtime service said it snapshots"
  say "the app woke as the process it was ($after), restored from its snapshot"
else
  say "frozen apps are stopped here, as the agent said: the app woke started afresh ($after)"
fi
holds "And where the system has CRIU, it wakes as the process it was, restored from its snapshot"
