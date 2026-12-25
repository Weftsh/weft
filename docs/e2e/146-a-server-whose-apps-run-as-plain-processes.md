# 146. A server whose apps run as plain processes is called out

## Last run

- Date: 2026-12-10
- Flow: A server whose apps run as plain processes is called out (decision 0167): a control plane in memory on 127.0.0.1:4790 with two real agents, srv_plain (`WEFT_RUNTIME=processes`, "apps run as plain processes of the agent's user") and srv_boxed (root, runc: "apps run in containers"); `weft servers diagnose srv_plain` printed "It runs apps as plain processes, so its apps cannot reach a private network (`journalctl -u weft-agent` says why)." under its agent's line, and srv_boxed's diagnosis said nothing of it; `--json` gave srv_plain's agent `plain_processes: true` and left the key out of srv_boxed's
- Result: Pass
