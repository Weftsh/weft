# 102. Upgrading from the releases before

The e2e stack can stay up: the upgrade test has its own ports and folders (decision 0116).

```sh
tools/upgrade-test.sh 07d2d2e 2ebeafb   # N-2 (migrations to 0057, no router handover), N-1 (the handover), N: this tree
tools/upgrade-test.sh 2ebeafb           # N-1 to N, its router handing over
```

The first run built 0.0.1 from 07d2d2e, 0.0.2 from 2ebeafb and 0.0.3 from this tree, each with the test's release key
built in, published them (archive, `SHA256SUMS`, its signature) on :4762, and installed 0.0.1: a control plane on a
throwaway Postgres on :4760, and an agent and a router started from `releases/current`. 0.0.1's CLI deployed a static
site and a Procfile app, built and run in runc's containers, and four visitors asked for them from then on. For each
upgrade, the new control plane started on :4761 and migrated the database (to 0060 on 0.0.2); the old one listed
projects, created one, and started again on the migrated database; then the new one took :4760 and named its own
release. The releases server logged the agent fetching `SHA256SUMS`, its signature and the archive of 0.0.2, then of
0.0.3; the agent said `took a release: stopping for it to start, the apps keep serving version="0.0.2"`, came back from it ("this
agent takes the releases Weft signs"), and was online at 0.0.2 by `weft servers list`; the same for 0.0.3. Each
upgrade took 28 s, the control planes' starts included.
The router stayed at 0.0.1 throughout, as a router from before decision 0115 does until it next starts, and served
the routes 0.0.2's and 0.0.3's agents wrote. On 0.0.3, a new commit of the app was deployed and its new answer
served. 34,367 visitors to each app were answered by it, and none was not.

From 2ebeafb alone, the router handed over too: "weft router serving in place of the router before it", the old one
"weft router handed over" with `pid=25348`, 0.0.2's router holding :8160; 16,802 and 16,804 visitors answered, none not.

The first run did not build 2ebeafb: one target folder for two source folders let cargo take 07d2d2e's `weft-domain`
for 2ebeafb's (CLAUDE.md, Known fixes); every release is now built from one folder. Last run 7 December 2026.

## Last run

- Date: 2026-12-07
- Flow: The upgrade test (decision 0116): 07d2d2e, 2ebeafb and this tree built as signed releases; Weft installed at the first, its agent taking each next release itself from the control plane that names it, each control plane started beside the one before (which still answered, wrote, and started again on the migrated database); 34,367 visitors to each app answered and none not, through two upgrades; from 2ebeafb alone, its router handed over as well, 16,802 and 16,804 answered and none not
- Result: Pass, after a fix to the test
