# 181. A server's install carries a key that works until its agent has its own

Every install (over SSH, the script `weft servers install-script` prints, a cloud server's first boot) carries an install
key, `wse1.`, which the control plane answers with the server's own key, `wsa1.`, in `x-weft-server-key`. The agent keeps
that in `server-key` in its data folder, mode 600, and calls with it from then on; once it has, its install's key, and
every one made before it, is refused (decision 0180). A control plane with no `WEFT_AGENT_TOKEN`, so agents call with
their servers' keys:

```sh
weft --json servers connect 127.0.0.1 --user root           # srv_07g90ebkrmr43029
weft servers install-script srv_07g90ebkrmr43029 > one.sh   # WEFT_AGENT_TOKEN=wse1.team_default.srv_….<stamp>.<signature>
WEFT_AGENT_TOKEN=<one.sh's key> WEFT_DATA_DIR=/tmp/w181a WEFT_RUNTIME=processes weft-agent &
stat -c %a /tmp/w181a/server-key                            # 600, a wsa1. key
curl -H "Authorization: Bearer <one.sh's key>" $CP/v1/agent/routes       # 401: "... has been used: the server has its own key now ..."
curl -H "Authorization: Bearer $(cat /tmp/w181a/server-key)" $CP/v1/agent/routes   # 200
# installed again: a new script, the agent stopped, server-key removed, the agent started with the new script's key
weft servers list                                           # online; every earlier install key 401
weft servers install-script srv_07g90ebkrmr43029 > nine.sh  # never run: its key 200 (handed the own key) until the agent next calls
```

A script made but never run keeps a key that works until a newer install of that server is used: the decision says so.

Since decision 0181 the server's own key and the install key open nothing on a call the agent's key pair did not sign,
so the plain `curl` calls above are now refused: flow 182 sends them signed.

Last run 11 December 2026: see below.

## Last run

- Date: 2026-12-11
- Flow: A server's install carries an install key (decision 0180): this build's control plane on a database of its own on a throwaway Postgres, with no operator agent token, so agents call with their servers' keys. `weft servers connect 127.0.0.1`, then `weft servers install-script` twice: each script held a `wse1.` key (117 characters), the second stamped 9 ms later, and neither held a `wsa1.` key. This build's agent, started with the first script's key (`WEFT_RUNTIME=processes`, a data folder of its own): within a second it kept `server-key`, a `wsa1.` key of 103 characters, mode 600, and the server read online. The first install key then answered 401, "this install key for srv_07g90ebkrmr43029 has been used: the server has its own key now. If the server lost it, install it again", and the control plane logged "called with an install key its own key has replaced, refused"; the kept key answered 200. Installed again by hand (a new script fetched, the agent sent SIGTERM and gone, `server-key` removed, the agent started with the new key): it kept the same own key and stayed online, but logged "a new key for this server cannot be kept in .../server-key: No such file or directory": two of its loops, answered at once, wrote one `server-key.partial` each other's way. A test of eight calls handed the key at once failed in its first round ("File exists", "No such file or directory"); the agent now keeps a handed key one call at a time, and the test passes. With that agent, installed again five times in a row: each kept its own key, mode 600, with no warning. Then each of the eight install keys made so far, the second (fetched and never run) included, answered 401, the kept key 200, and the server read online. A ninth script, fetched and never run, answered 200 with the server's own key handed in `x-weft-server-key`, twice, and 401 1.6 s later, once the agent had called with its own key again
- Result: Pass
