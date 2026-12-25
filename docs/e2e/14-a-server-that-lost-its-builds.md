# 14. A server that lost its builds

Deploy `shop` and `site`, push a new commit to `acme/shop` without deploying it, then `tools/e2e/down.sh`,
remove `$WEFT_E2E/data-a` and `tools/e2e/up.sh` again (Postgres keeps everything). The agent asks for the
routed revisions it has no build for, and each is built again there: both answered within a second of the
agent starting, `shop` still as deployed (rebuilt at its deployment's commit, not at the branch's new tip),
and each project still has its one deployment. The jobs table shows `rebuild:<revision>:srv_a:<folder id>`.

The first run failed: the apps answered 503 until someone deployed again, with nothing rebuilding them, and
the router's answer showed the build's path on disk to visitors (now only in the router's log).

Then a rebuild that fails: before `up.sh`, move `$WEFT_E2E/git/acme/shop.git` aside. `site` is rebuilt; `shop`
answers 503 and its rebuild job is `failed` ("does not appear to be a git repository"). Put the repository back:
`shop` still answers 503 for the rest of that ten-minute round, and is rebuilt and answering within seconds of
the next (`rebuild:<revision>:srv_a:<folder id>:<round>`, one job a round, still one deployment). Before decision
0039 it answered 503 for good: `specs/tla/Rebuild.tla` found that, and this run is the fix seen working.

## Last run

- Date: 2026-12-02
- Flow: A server that lost its builds (a new data folder) builds its apps again, from the commits they were deployed at, and one that failed in the next round
- Result: Pass, after two fixes (decisions 0036 and 0039)
