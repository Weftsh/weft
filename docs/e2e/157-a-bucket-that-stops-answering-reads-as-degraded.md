# 157. A bucket that stops answering reads as degraded

Each server says whether the team's bucket answers it on every claim, and the control plane keeps since when, by its
own clock (decision 0169). On `up.sh`'s stack started with `WEFT_STORAGE_PRIVATE_ENDPOINTS=1`, with moto on
127.0.0.1:5056 and a bucket `e2e-weft` in it (flow 24):

```sh
AWS_SECRET_ACCESS_KEY=x weft storage connect --endpoint http://127.0.0.1:5056 --region us-east-1 \
  --bucket e2e-weft --access-key-id x
weft deploy site                     # the build and its cache reach the bucket
kill <moto's pid>; weft deploy site  # live from the server's disk; the bucket refused
weft storage show; weft servers diagnose srv_a
# moto again, the bucket made again: time how long until `weft storage show` no longer says Degraded
```

Read the Degraded line, the server, since when and why (a cause said once, naming every kind of call it stopped), the
same in the diagnosis and in `weft mcp`'s `show_storage`; then the build that waited sent once the bucket answers
(`weft logs site`) and the notice gone within about 80 s of the bucket coming back. Disconnecting the bucket clears it.

Last run 10 December 2026: see below.

## Last run

- Date: 2026-12-10
- Flow: A bucket that stops answering reads as degraded (decision 0169): on `up.sh`'s stack on this build, with moto as the team's bucket (`e2e-weft`) and `weft storage show --json` answering `"degraded": []`, a deploy of site left its build and cache in the bucket. moto stopped (13:48:06.37), the next deploy went live from srv_a's own disk, and within a second `weft storage show` read "Degraded: the bucket stopped answering one of the team's servers. Builds made there wait on its disk and are sent once it answers." with `srv_a  0s ago` and why, and `weft servers diagnose srv_a` "The bucket stopped answering it 0s ago: ...". The reason first said the same cause four times, once per kind of call; after a fix it reads "the store could not write, read, delete or list: io: Connection refused (os error 111)", and the agent started again on it still said so, the control plane keeping "1m ago" from the first word. moto back with the bucket made again (13:49:44): the agent's next try sent the waiting build at 13:50:34 ("kept this build in the team's bucket now that it takes it"), and the notice went with its next claim, 70 s after the bucket came back. A second outage read the same through `weft mcp`'s `show_storage`; `weft storage disconnect` cleared it
- Result: Pass, after a fix
