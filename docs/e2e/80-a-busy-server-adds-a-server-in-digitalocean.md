# 80. A busy server adds a server in DigitalOcean, and its busiest app moves there

A control plane on :4790 with data in memory, `tools/e2e/cloud.mjs` on :4792 and all three providers' API URLs
pointed at it, and srv_own as a real agent and router (`WEFT_MEMORY_MB=4096 WEFT_CPUS=1`, its router on
127.0.0.1:8091, started under `umask 022`). Two repositories in a local git folder (`WEFT_GIT_BASE=file://...`),
each a Procfile `web: python3 server.py` whose server answers its own name and runs a thread that keeps a processor
busy for part of each second: acme/hot about 65% of the time, acme/warm about 30%.

```sh
DIGITALOCEAN_TOKEN=e2e-do $W clouds connect digitalocean --region fra1 --max-servers 2
$W projects create hot --repo acme/hot && $W deploy hot
$W projects create warm --repo acme/warm && $W deploy warm
$W metrics hot; $W metrics warm; $W activity; $W servers list
```

Connecting said "Connected digitalocean in fra1: ... about $48.00 a month at most: $24.00 each". Both apps were built
and run in runc on srv_own (1024 of 4096 MB) and answered `hot` and `warm` through its router. `weft metrics` gave hot
about 38.4 s of CPU each minute and warm 17.5 s: 93% of srv_own's one processor. Three whole minutes after that began,
the activity log said "autoscaler: added srv_tacyhv8j6459vmqq in digitalocean, near its limit: 1 of 2 servers, so one
more and Weft adds no more; raise it with `weft clouds limit digitalocean 4`", because "apps set aside 1024 of 4096 MB
on active servers (25%); srv_own's apps used 93%, 93% and 93% of its 1 processor in the last 3 minutes, above 80%, and
no quiet server has room for one of its apps": memory alone would have added nothing. The stand-in held droplet 1,
`weft-srv-tacyhv8j6459vmqq`, in fra1. A real agent and router were then started with that server's id, as its install
would on a booted droplet (127.0.0.2, 4096 MB, two processors), and it came online with nothing on it.

Once the five-minute cooldown had passed, the log said "autoscaler: moving hot's production from srv_own to
srv_tacyhv8j6459vmqq", because "srv_own's apps used 93%, 93% and 93% of its 1 processor in the last 3 minutes, above
80%; srv_tacyhv8j6459vmqq is quiet and has room for it". hot, built again there from the same commit, was running on
the new server ten seconds later, and `weft servers list` showed warm on srv_own and hot on the new server, "srv_own
forwards its requests until its names point at srv_tacyhv8j6459vmqq": hot answered 200 through either router, warm 200
through srv_own's. From then on hot used about 38.5 s a minute on the new server (32% of its two processors) and warm
17.7 s on srv_own (29.5%), and the autoscaler wrote nothing more. (The uptime check, which cannot look up
`*.weft.localhost` from the control plane, said both productions were down, as in any local run.) Ten minutes after
the switch the log said "autoscaler: moved hot's production from srv_own to srv_tacyhv8j6459vmqq": "it runs there, and
the names point there"; srv_own's router then answered 404 "No app is deployed at hot.weft.localhost." while the new
server's answered `hot`. Last run 6 December 2026.

Run again on 23 December 2026 for the labels (decision 0093), on Postgres with the Hetzner stand-in and plain processes:
srv_a (2048 MB, one processor) ran the previews of shop and hot, hot keeping 90% of its processor busy, and srv_b
(4096 MB) was labelled `prod`. Nothing moved to srv_b: "autoscaler: added srv_…", as "no quiet server that takes one of its
apps has room for it", and, once that server called in with 200 MB, "autoscaler: held at the limit of 1 server in
hetzner". From nothing again, with srv_c (3072 MB) labelled `preview` beside srv_b: "autoscaler: moving hot's previews from
srv_a to srv_c", and hot's previews ran there 20 seconds later. Other work on the machine that takes hot's processor
from it for a minute makes srv_a busy no more, and the walk then waits for nothing.

## Last run

- Date: 2026-12-06
- Flow: A busy server adds a server in DigitalOcean, and its busiest app moves there: srv_own's one processor kept at 93% by two real apps (hot and warm, each burning CPU in runc) for three minutes; the autoscaler adding a server in the DigitalOcean stand-in, saying why; that server's real agent and router coming online with two processors; after the cooldown, hot moved there while srv_own's router forwarded its requests, warm left where it was, and both servers then under 35%, so nothing more was done
- Result: Pass (decision 0093)
