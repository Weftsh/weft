# 159. Replicas follow how an app answers

An app that answers one request at a time is given another replica before eight wait on it (decision 0170). On
`up.sh`'s stack with room on srv_a (`WEFT_E2E_MEMORY_MB=16384`), acme/queue (from `tools/e2e/repos.sh`) deployed as
`queue`:

```sh
for i in $(seq 12); do r queue.weft.test /calm; done     # one after another: the calm speed
jq '.replicas' /tmp/weft-e2e/data-a/apps.json              # by project and revision: count and learnt
for c in 1 2 3 4; do (end=$((SECONDS+5)); while [ $SECONDS -lt $end ]; do r queue.weft.test /who; done) & done; wait
jq '.answers, .peaks' /tmp/weft-e2e/data-a/load.json; pgrep -fc 'python3 server.py'
# a minute and more with nothing: one replica again; then 12 more one after another
```

Read the calm speed the agent keeps (`learnt.calm`, ten answers or more, the middle one about 100 ms), then, with four
waiting, the router's middle answer more than twice that, the target it learnt (`target_in_flight`, under eight), a
second replica listening and `/who` answered by both; after the burst, one replica again a minute on, the target kept
until calm answers on one replica forget it. The same burst at an app that answers several at once (front) learns
nothing and stays on one replica.

Last run 10 December 2026: see below.

## Last run

- Date: 2026-12-10
- Flow: Replicas follow how an app answers (decision 0170): on `up.sh`'s stack on this build (`WEFT_E2E_MEMORY_MB=16384`, where srv_a had no memory left for another replica), queue (acme/queue, Python's single-threaded `http.server`, 0.1 s an answer) on srv_a: 12 requests one after another, each 0.102 s at curl, and the agent kept its calm speed, 13 answers, the middle one 100.35 ms. Four clients for five seconds (15:13:39.8): each one's first four or five answers took about 394 ms, then about 190 ms, once the agent had learnt 3 in flight a replica (the router's middle answer 192.5 ms over 70, more than twice calm, its busiest replica 4) and run `web-2` beside `web`, `/who` answered by two pids in turn and `pgrep -fc 'python3 server.py'` 3, then 6; 70 answered, all 200. One replica again at 15:14:58, 74 s after the last request, the target still kept; 12 more one after another and it was forgotten. front (Node, answering several at once) given the same: 1,705 answers four at a time, the middle 0.5 ms against a calm 0.75 ms, nothing learnt, one replica
- Result: Pass
