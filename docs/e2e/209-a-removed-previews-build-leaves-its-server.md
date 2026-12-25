# 209. A removed preview's build leaves its server

A server deletes the builds of a removed preview within a quarter of an hour (decision 0271): it asks the control plane
as it starts and every ten minutes after. Production keeps what it serves and can go back to. On the stack, once a
preview is removed as in [flow 206](206-a-branchs-preview-removed-by-hand.md):

```sh
du -sm $E/data-a; ls $E/data-a/builds/*/                       # before
grep 'build of a removed preview' $E/agent-a.log               # one line for each
du -sm $E/data-a; ls $E/data-a/builds/*/                       # production's builds alone, and it still rolls back
```

Last run 25 December 2026: see below.

## Last run

- Date: 2026-12-25
- Flow: The build of a removed preview leaves its server (decision 0271): `tools/factory/stack.sh up` on Postgres, apps as plain processes, shop from acme/shop with a branch `feature/login` that adds a file of 30 MB, deployed twice, then promoted. `weft previews remove shop feature/login` said "2 deployments.", its address was 404 and production answered; the data folder held 377 MB. Nine minutes later, at the agent's next question, its log said "deleted the build of a removed preview" of both, the folder held 262 MB, and no file of either was left in `builds/`, where main's build and production's own of the promoted preview were whole. Both stayed in the list as removed, with 16 lines of build log each; `weft rollback shop` served main's again. The operator's agent token was answered `{"gone":[]}` of a project that does not exist, and a call with no key 401. Then a preview deployed and removed, the agent restarted and the control plane held still (`kill -STOP`): after 52 s the agent said the question was not answered and all three builds were still there (319 MB); 10 s after the control plane went on, the removed one was gone (262 MB), and production answered.
- Result: Pass
