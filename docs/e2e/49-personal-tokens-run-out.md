# 49. Personal tokens run out

The stack, its control plane restarted on the new build against the stack's Postgres, which applied migration 0035 (the
stack had one agent token and no personal one). The backfill was replayed inside a transaction, rolled back, on two
personal rows written as a control plane before it would: one made 200 days ago was given 30 days from now, one made 10
days ago 80 days, 90 from when it was made.

```sh
WEFT_CONFIG_DIR=<a folder of its own> weft login --no-browser   # its page followed through the GitHub stand-in as octocat
WEFT_CONFIG_DIR=... weft whoami; $W tokens list
# the token's personal_expires_at set a second into the past in Postgres
WEFT_CONFIG_DIR=... weft projects list; $W tokens list
WEFT_CONFIG_DIR=... weft login --no-browser; WEFT_CONFIG_DIR=... weft projects list
```

`weft login` said "Signed in as octocat. Your token is kept in .../credentials.json; it works for 90 days, then run
`weft login` again.", and the browser's redirect to the CLI carried `expires_at` (4 March 2027) and `days=90` beside the
token. `weft whoami` said "octocat (a member of this team)"; `weft tokens list` listed it as "(weft login) ... octocat
for 90 more days" beside the agent token's "for 30 more days". Once its moment had passed, `weft projects list` with it
was refused ("send `Authorization: Bearer <token>` with a valid token: run `weft login`, ...", exit 4) and the list said
"stopped". `weft login` again made a token that listed the projects. The dashboard's team tokens, signed in as octocat,
read "Reaches everything its person may do, for 90 more days · octocat's" for the new one and "stopped" for the old one,
which was then revoked. Last run 4 December 2026.

## Last run

- Date: 2026-12-04
- Flow: Personal tokens run out: migration 0035 on the stack's Postgres, its backfill replayed on old-style rows (one 200 days old given 30 days, one 10 days old 80); `weft login` saying its token works for 90 days, listed so by the CLI and the dashboard; the token refused with exit 4 once its moment passed, listed as stopped, and `weft login` again making one that works
- Result: Pass (decision 0066)
