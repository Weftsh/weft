# 169. The offline entry says what became of a server's apps

The entry that tells a team its server went offline asks the server's router from outside first, as the failover pass
does, and reads what is still placed on it (decision 0177): a router that answers means a server only cut off, whose
apps keep serving; one that does not means a failed server, whose apps were started elsewhere or, where no other server
took them, stay on it. Set up as for 167, with shop on srv_two:

```sh
kill -KILL $SRV_TWO_AGENT          # cut off: its router still answers
$W activity     # srv_two went offline: its apps keep serving as they were, and deploys to it wait until it is back
# start srv_two's agent again; once it is back online, stop the whole machine as in 167:
$W activity     # srv_two went offline and its router does not answer: any apps it ran were started again on …
# then srv_one the same way, with no other server online:
$W activity     # srv_one went offline and its router does not answer: its apps stay on it until it is back, or …
```

Last run 11 December 2026: see below.

## Last run

- Date: 2026-12-11
- Flow: The offline entry says what became of a server's apps (decision 0177): set up as for 167, this build's control plane on Postgres, srv_one at 127.0.0.1 (2048 MB) and srv_two at 127.0.0.2 (4096 MB), each a real agent and router at port 80; shop placed on srv_two and answering "hello from shop" there. Cut off (srv_two's agent killed, its router left up): 81 s later the log said "srv_two went offline: its apps keep serving as they were, and deploys to it wait until it is back", and shop still answered 200 at 127.0.0.2. The agent started again ("back online after 1 minute"), then the whole machine stopped at once: 30 s later "started shop's production again on srv_one: srv_two stopped answering", and 30 s after that "srv_two went offline and its router does not answer: any apps it ran were started again on the team's other servers"; shop answered 200 at 127.0.0.1. Then srv_one stopped the same way with no other server online: 55 s later "srv_one went offline and its router does not answer: its apps stay on it until it is back, or until another of the team's servers takes them", and `weft servers list` still placed shop on srv_one
- Result: Pass, after a fix
