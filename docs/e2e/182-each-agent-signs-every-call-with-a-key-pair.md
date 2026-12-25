# 182. Each agent signs every call with a key pair of its own

An agent makes an Ed25519 key pair the first time it starts (the secret it is derived from kept in `call-key` in its
data folder, mode 600) and signs every call with it (`x-weft-call-key`, `x-weft-call-signature`): the method, the path,
the time, the body's SHA-256 and the `Authorization` header. The first signed call with an install key binds the install
to that pair; from then on the server's own key, and the install key, open nothing on a call another pair signed, an
unsigned call, or one signed more than five minutes from the control plane's clock (decision 0181). A control plane with
no `WEFT_AGENT_TOKEN`, and a recorder between it and the agent:

```sh
weft --json servers connect 127.0.0.1 --user root           # srv_hpvn5fxmzf9adzpv
weft servers install-script srv_hpvn5fxmzf9adzpv > one.sh   # a wse1. key; the script removes server-key and call-key
WEFT_AGENT_TOKEN=<one.sh's key> WEFT_DATA_DIR=/tmp/w182/a WEFT_RUNTIME=processes weft-agent &
stat -c %a /tmp/w182/a/server-key /tmp/w182/a/call-key      # 600 600
psql -c "select left(call_key, 12) from install_keys"       # ed25519:f87b
curl -H "Authorization: Bearer $(cat /tmp/w182/a/server-key)" -X POST $CP/v1/agent/claim   # 401: "... unsigned ..."
as="env WEFT_API_URL=$CP node tools/e2e/as-server.mjs"      # signs with a key pair of its own; the server's key is in <folder>/key
(umask 077; mkdir own one; cp /tmp/w182/a/server-key own/key; sed -n 's/^WEFT_AGENT_TOKEN=//p' one.sh > one/key)
$as own POST /v1/agent/claim body.json                      # 401: "... signed with another key pair ..."
$as one POST /v1/agent/claim body.json                      # 401: "... someone else may hold a copy of the install ..."
replay.py claim.json; replay.py claim.json path; replay.py claim.json body   # 200; 401; 401
# 335 s later: replay.py claim.json                         # 401: "... more than five minutes from ..."
cp /tmp/w182/a/server-key /tmp/w182/b/ && WEFT_DATA_DIR=/tmp/w182/b weft-agent &   # refused on every call, each logged
# installed again: a new script, the agent stopped, server-key and call-key removed, started with the new key
psql -c "select left(call_key, 12) from install_keys"       # ed25519:fbb2
WEFT_AGENT_TOKEN=<one.sh's key> WEFT_DATA_DIR=/tmp/w182/c weft-agent &   # 401: "... has been used ... install it again"
```

`body.json` is a claim's body, `{"server":"srv_hpvn5fxmzf9adzpv"}`; `replay.py` sends the recorder's newest
claim again, as it was or with another path or a space before its body.

Last run 25 December 2026: see below.

## Last run

- Date: 2026-12-25
- Flow: Each agent makes a key pair and signs every call (decision 0181): the stack of `tools/factory/stack.sh`, whose control plane has an operator's agent token too, which nothing below used, and between it and the agent a recorder that kept the newest signed claim. `weft servers connect 127.0.0.9`, then `weft servers install-script`: a `wse1.` key of 117 characters, and the script removes `call-key` with `server-key`. The agent, started with that key (`WEFT_RUNTIME=processes`, a data folder of its own): it kept `server-key` (103 bytes) and `call-key` (64 bytes), both mode 600, the install's row bound `ed25519:c388…`, and the server read online. Sent straight to the control plane, each answered 401: the server's own key unsigned, with curl ("this call carries srv_…'s key unsigned: the key opens nothing without the key pair its agent made when it was installed ..."); with `tools/e2e/as-server.mjs`, so signed by another key pair, the server's own key ("... signed with another key pair ...") and the install key ("... was first used by an agent with another key pair: someone else may hold a copy of the install. Install the server again"). The agent's own claim sent again answered 200 as it was; 401 with another path or a space before its body ("this call's signature does not match the call and the key in x-weft-call-key ..."), and 401 335 s later ("... more than five minutes from the control plane's clock ..."). The agent restarted with the same folder and install key kept both files unchanged. A second agent given a copy of `server-key` in a folder of its own was refused, "signed with another key pair". Installed again by hand (a new script, the agent stopped, `server-key` and `call-key` removed, the agent started with the new key): it bound `ed25519:52ba…` and the server read online; an agent in a fresh folder with the first install's key was handed no key and refused, "this install key for srv_… has been used: the server has its own key now. If the server lost it, install it again"
- Result: Pass
