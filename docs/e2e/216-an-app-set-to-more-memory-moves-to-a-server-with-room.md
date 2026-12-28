# 216. An app set to more memory than its server has moves to one with room

An app whose next deploy needs more memory than its server has left moves to a server that has it, is deployed there, and
answers all along (decision 0257, choice 6).

```sh
WEFT_E2E_MEMORY_MB=1024 tools/factory/stack.sh up && source tools/e2e/env.sh
$W projects create shop --repo acme/shop && $W deploy shop && ready shop
WEFT_RUNTIME=containers WEFT_MEMORY_MB=4096 tools/e2e/server.sh start b    # without WEFT_RUNTIME where runc cannot run
H=$(host shop.weft.localhost)
while sleep 1; do curl -s --noproxy '*' -o /dev/null -w '%{http_code} %{time_total}\n' -H "Host: $H" http://127.0.0.1:8080/; done > asked.log &
$W projects update shop --memory-production 2048
$W deploy shop && $W deployments list shop    # it waits: shop needs 2048 MB, and srv_a has room for 1024 MB
$W activity                                   # within half a minute: moving shop's production from srv_a to srv_b, and why
$W servers list                               # then shop on srv_b, 2048/4096 MB, and 0/1024 MB on srv_a
find /sys/fs/cgroup -path '*weft*' -name memory.max -exec grep -H . {} +    # memory.limit_in_bytes on cgroup v1
kill %1; cut -d' ' -f1 asked.log | sort | uniq -c    # only 200
```

## Last run

- Date: 2026-12-28
- Flow: An app set to more memory than its server has moves to one with room: in containers on GitHub's runner (cgroup v2), and as plain processes. The new deploy ran on srv_b 35 and 39 s after it was asked for, `memory.max` there was 2147483648 (536870912 on srv_a before), and all 33 and all 37 requests at srv_a's router were answered 200, the slowest in 9.7 and 9.9 s, held while the app changed servers
- 2026-12-28, set by the command, as plain processes: placed on srv_b within 8 s, all 64 requests at srv_a's router answered 200, the slowest in 10.1 s
- Result: Pass
