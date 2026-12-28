# 186. One app cannot fill its server's disk

The agent keeps 10% of its disk's space and 5% of its inodes free (`WEFT_DISK_FLOOR`). Under the floor it removes the
builds no table routes, oldest first, then stops the app whose folder grew most, keeping its files; nothing new builds
or runs until there is room, and a deploy starts the new revision (decision 0185). A data folder on a small disk, and
an app that writes a megabyte a visit:

```sh
mount -t tmpfs -o size=48m tmpfs /tmp/w186/a                  # the server's data folder
WEFT_DATA_DIR=/tmp/w186/a weft-agent &                        # "keeps some of the disk ... space_percent=10 inodes_percent=5"
for i in $(seq 60); do curl -H 'Host: shop.weft.localhost' http://127.0.0.1:18680/; done  # weft-bare-host: agent-only setup, no env.sh host (#1554); 503 once under 10%
weft deployments list shop                                    # failed: "its server stopped it ..."
weft deploy shop                                              # failed while short: "... keeps 10% free ..."
rm <some of visits/>; weft projects update shop --production-branch v2; weft deploy shop   # v2 runs
touch -d '2 hours ago' <the old build's deploy.json>; dd if=/dev/zero of=/tmp/w186/a/ballast bs=1M count=14
```

Last run 11 December 2026: see below.

## Last run

- Date: 11 December 2026
- Flow: One app cannot fill its server's disk (decision 0185): this build's control plane in memory on 127.0.0.1:4790, a server connected as 127.0.0.1 whose agent (apps as plain processes) and router (:18680) keep their data on a 48 MB tmpfs, and shop's repository, whose app writes 1 MiB into `visits/` at each visit and says how many it keeps. The agent's first lines said it "keeps 10% of the space and 5% of the inodes of the disk /tmp/w186/a is on free for the apps it runs (WEFT_DISK_FLOOR)"; with `WEFT_DISK_FLOOR=ten`, then `60`, it stopped at once: "the disk floor is a percent of the disk from 1 to 50, like `10`". Production built and ran with 97.51% free and the 1 MiB reserve kept. Visits every 0.25 s: visit 43 was answered at 7.91% free and visit 44 503, "This app was stopped: it was filling its server's disk.", `cache-control: no-store`; the agent logged "7% of its space is free, and it keeps 10% free ... stopped prj_…/rev_h58fjdjne4j8mgwt, which was writing to its folder", wrote it in `filled-disk.json`, let go of its reserve (free 9.99%) and kept all 43 files; the project's log said "stopped this app ... Its files are kept; deploy again to start it". Read 1.5 s after the stop, `weft deployments list` still said running; it said failed, "its server stopped it: it was writing while the server's disk was nearly full. Deploy it again to start it", at the agent's next turn (a second stop, of v2 at 22:52:41, read failed by 22:53:05). The agent restarted: no app process ran and the visit was answered 503. A deploy of main made then failed: "this server's disk is nearly full: 9% of its space is free, and it keeps 10% free for the apps it runs (decision 0185)". 15 of the files removed by hand: free 39.16%, the reserve kept again; production's branch set to `v2` and deployed: running, "shop v2: 1 visits kept". The stopped revision stayed in `filled-disk.json` while main's preview still routed it, and went (`[]`) once main was deployed again. Its build made two hours old (`touch -d`) and the disk filled to 7.29% with a 14 MiB file: the agent logged "removed the build of prj_…/rev_h58fjdjne4j8mgwt, which nothing here runs", free went to 65.93%, no file of that revision was left beside the builds (its variables and log too), nothing was stopped and v2 still answered. Run first on the build before, this flow found two faults, fixed and tried here: measured only once under the floor, the app took the disk from 10.0% to 0% before the agent's second look; and its stop could not be written ("cannot write /tmp/w186/a/filled-disk.json: No space left on device"), so the app ran on.
