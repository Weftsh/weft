# 58. Membership read again on a refresh

A control plane on :4790 with data in memory, signing people in at a GitHub stand-in of its own on :4793
(`WEFT_E2E_ADMINS=monalisa:acme,octocat:acme`: GitHub says both are in acme), and srv_a's agent and router, the router
on 127.0.0.1:8091. The control plane and the router run under libfaketime (`apt-get install faketime`), with
`FAKETIME_TIMESTAMP_FILE` naming a file that holds the clock's offset and `FAKETIME_DONT_FAKE_MONOTONIC=1`, so an hour
passes by writing `+61m` to the file; the agent keeps the real clock.

```sh
weft projects create site --repo acme/site; weft access allow site org:acme; weft members add octocat
weft deploy site --branch feature/login   # a branch made in a copy of tools/e2e/repos.sh's acme/site
# in Chromium, as monalisa and as octocat in two contexts: open feature-login--site.preview.weft.localhost:8091
# the clock to +59m: both open it again; the stand-in restarted saying only octocat is in acme
# the clock to +61m: both open it again; /v1/me with each one's first session cookie, then octocat's new one
```

Both went through GitHub at first and saw "site v1"; each grant said acme and ran out 60 minutes after it was
signed. At 59 minutes both opened the preview again without going through GitHub, and so did monalisa once GitHub no
longer listed monalisa in acme: nothing tells Weft, and the grant still held. At 61 minutes octocat's first session still
answered `/v1/me` with 200 (it lasts 12 hours for the dashboard and API). Then both browsers went through GitHub on
their next page load (the stand-in asks for the login each time, where GitHub returns at once for an app already
authorised): monalisa got "Not allowed: monalisa is not allowed to open this preview", and octocat saw "site v1"
with a new grant, again for 60 minutes. Their first sessions then answered 401, and octocat's new one 200. At 62
minutes octocat opened the preview without GitHub. `weft logs site` had "refused monalisa (GitHub) ... as they
signed in: the project's policy keeps them out". Last run 5 December 2026.

## Last run

- Date: 2026-12-05
- Flow: Membership read again on a refresh: monalisa and octocat of GitHub's acme opening a preview that lets acme in, in Chromium through a GitHub stand-in; grants running out an hour after GitHub was read; at 59 min both let in without GitHub; monalisa dropped from acme on GitHub; at 61 min both sent through GitHub, monalisa refused and octocat let in again; their first control-plane sessions ended by the new ones; the refusal in the access log
- Result: Pass (decision 0072)
