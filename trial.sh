# app $1: on srv_a (1024 MB), set to 2048 MB, deployed; asked each second at srv_a's router all along
source $GITHUB_WORKSPACE/tools/e2e/env.sh
cd /tmp
limits() { find /sys/fs/cgroup -path '*rev_*' -name memory.max 2>/dev/null | while read -r f; do echo "$f = $(cat "$f")"; done; runc --root /tmp/weft-e2e/data-$1/containers/state list; }
P="psql -qAt postgres://weft@127.0.0.1:13432/postgres"
$W projects create shop --repo acme/shop | head -2; $W deploy shop | head -2; ready shop
WEFT_RUNTIME=containers WEFT_MEMORY_MB=4096 $GITHUB_WORKSPACE/tools/e2e/server.sh start b | tail -1
$W servers list
echo "== before, srv_a"; limits a
H=$(host shop.weft.localhost); echo "host $H"
( while [ ! -e /tmp/claude-hand-stop ]; do echo "$(date +%T) $(curl -s --noproxy '*' --max-time 35 -o /dev/null -w '%{http_code} %{time_total}' -H "Host: $H" http://127.0.0.1:8080/)"; sleep 1; done ) > $1 &
sleep 3
$P -c "UPDATE projects SET memory_production_mb = 2048 WHERE name = 'shop' RETURNING name, memory_production_mb"
date +%T; $W deploy shop | head -3; $W deployments list shop | head -4
for i in $(seq 75); do $W servers list | grep -q "2048/4096" && s=$($W deployments list shop --json | python3 -c "import sys,json; print(json.load(sys.stdin)[0]['status'])") && [ "$s" = ready ] && break; sleep 1; done
date +%T; sleep 5; touch /tmp/claude-hand-stop; wait
echo "== after, srv_a"; limits a; echo "== after, srv_b"; limits b
$W deployments list shop | head -4; $W servers list; $W activity | head -12
awk '{print $2}' $1 | sort | uniq -c; sort -k3 -n $1 | tail -1

grep -h "run in containers\|plain processes" /tmp/weft-e2e/agent-*.log
