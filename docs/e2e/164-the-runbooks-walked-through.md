# 164. The runbooks, walked through

What `docs/guide.md` ("Going back") and `docs/self-hosting.md` ("When something goes wrong") tell a person to do, done on
`up.sh`'s stack (`source tools/e2e/env.sh`), with a project whose repository takes a push (`$E/work/site`, pushed to
`$E/git/acme/site.git`):

1. Deploy twice, then `weft rollback <project>`: the build before serves within seconds, with no build. Push again:
   the new build is ready but production stays where it was rolled back to until `weft promote <project> <id>`.
2. `weft bypass create <project>` twice; `weft bypass revoke <project> <id>` of one: it is refused (401) on its next
   request, the other still opens the preview.
3. `weft access allow <project> share-links`, `weft share <project>`, open the link, then `weft access deny <project>
   share-links`: the link's cookie is refused within seconds.
4. `weft tokens create --name ci --project <project>`, use it, `weft tokens revoke <id>`: exit 4 on its next use.
5. With a visitor on production, stop the control plane and start it again with a new `WEFT_TOKEN`: the old token is
   refused, the agent calls in again, and every visitor is answered.

Last run 10 December 2026: see below.

## Last run

- Date: 2026-12-10
- Flow: The runbooks walked through (docs/guide.md, "Going back"; docs/self-hosting.md, "When something goes wrong"): on `up.sh`'s stack on this build, project rb from acme/site. v1 then v2 live; `weft rollback rb` said "rb now serves rev_t7jcmv7ndret2tsn" and the router served v1 within about a second, with no build. v3 pushed: built ready while production stayed on v1 (held, decision 0040), and `weft promote rb rev_cwgtdq9yyygg7efd` made it live in about 2 s; v4 pushed went live by itself. The preview answered 401 to nobody and 200 to `x-weft-protection-bypass` with a token from `weft bypass create rb`; of two such tokens, `weft bypass revoke rb <id>` had the first refused (401) on the next request while the second still opened it. `weft share rb` was refused until `weft access allow rb share-links`; then the link answered 303 with a cookie that opened the preview, and `weft access deny rb share-links` had that cookie refused within 0.5 s while a bypass token still worked. An agent token (`weft tokens create --name ci --project rb --reach production`) listed its deployments, was refused another project's creation (exit 4), and after `weft tokens revoke` was refused at once (exit 4). The operator's token rotated: the control plane stopped (SIGTERM) and started again with a new `WEFT_TOKEN`; the old one was then refused (exit 4), the new one answered, srv_a, calling in with `WEFT_AGENT_TOKEN`, read online within 2 s, and a rollback made through it went live in 0.5 s. A visitor every 50 ms to rb's production, through both of the control plane's restarts and the minute it was down between them: 1058 of 1058 answered
- Result: Pass
