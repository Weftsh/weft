# 16. A server's own key

`weft servers connect 127.0.0.1 --user deploy --port 2222`, then `weft servers install-script <id>` twice: the
same script both times, and its `WEFT_AGENT_TOKEN` is `wsa1.team_default.<id>.<signature>`, not the operator's
agent token. Start a second agent with that key as `<id>` (with `WEFT_MEMORY_MB=8192`, so new apps land there)
and a router on :8081, then create and deploy `shop`: it is placed on `<id>`, built by that agent and served by
its router, and `srv_a` builds nothing. An agent started with the same key as `srv_a` logs "this agent's key is
<id>'s: it cannot act as srv_a" and is given nothing; one with the key's last character changed is refused
(401). Restart the control plane (same `WEFT_SECRET_KEY`): the install script is unchanged, and the next deploy
is claimed and built by the keyed agent without restarting it.

## Last run

- Date: 2026-12-02
- Flow: A server's own key: the agent it installs builds and serves as that server, and no other; a changed key is refused; keys outlive a restart
- Result: Pass (decision 0041)
