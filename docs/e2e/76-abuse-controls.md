# 76. Abuse controls

The stack with the three settings (decision 0088):
`WEFT_OPEN_SIGN_UP=1 WEFT_SIGN_UP_MIN_ACCOUNT_DAYS=30 WEFT_PROJECTS_PER_DAY=2 WEFT_SERVERS_PER_DAY=1 tools/e2e/up.sh`.
The control plane logs "held back (decision 0088): a team of one's own only for a GitHub account at least 30 days old;
each team adds at most 2 projects and 1 server a day". The GitHub stand-in says a login ending in `-new` was made an
hour ago and every other in 2011.

```sh
$W projects create site --repo acme/site      # exit 6, the name taken: its slot is given back
$W projects create shop --repo acme/shop      # created
$W projects create edge --repo acme/edge      # created
$W projects create docs --repo acme/docs      # exit 9: "This team has added 2 projects in the last 24 hours, as many
                                              # as this control plane allows in a day: the next can be added in 24 hours."
$W --json projects create docs --repo acme/docs   # {"code": "rate_limited", ...}, exit 9
$W servers connect 203.0.113.10 --user deploy     # connected
$W servers connect 203.0.113.11               # exit 9, "added 1 server in the last 24 hours"
$W servers remove <the first>                 # removed
$W servers connect 203.0.113.11               # still exit 9: a server removed still counts for the day
```

`allowance_taken` in Postgres then held 2 project slots and 1 server slot.

`weft login` as mona-new, signed in at the stand-in in Chrome, then "Sign the CLI in": the browser and the CLI (exit 4)
both said "mona-new's GitHub account is 0 days old: a team of your own here needs one at least 30 days old, in 30
days. A member of a team can add you now with `weft members add mona-new`." `weft login` as hubber gave a team of
their own; its third project that day was refused with exit 9, as the operator's had been: each team has its own
allowance. `weft members add mona-new` with hubber's token, then `weft login` as mona-new: signed in, on hubber's team.
Through `weft mcp` with hubber's token, `create_project` answered `isError` with the same words and `(rate_limited)`.

Then the dashboard at `http://127.0.0.1:4700/`:

- Signed in as mona-new before being added: "You are not on a team yet", then the same words as the CLI, with
  `weft members add mona-new` as code.
- Signed in as hubber, "New project" for a third project that day: the form said the team's allowance was spent, in
  the same words, and the project list kept its two.

Every screen was looked at at 1280 and 390 px, in light and dark; nothing scrolled sideways. The only failed
responses were the 401s before signing in, mona-new's 403s from `/v1/me` and `/v1/projects`, and the 429 of the
refused project. Last run 6 December 2026.

## Last run

- Date: 2026-12-06
- Flow: Abuse controls: two projects a day, the third refused with exit 9 and `rate_limited` from the CLI, `weft mcp` and the dashboard's New project, a refused name giving its slot back; one server a day, still refused after the first was removed; `weft login` and the dashboard telling a GitHub account an hour old how long to wait, then signing it in once a team added it; each team with an allowance of its own; at 1280 and 390 px, light and dark
- Result: Pass
