# 0066. Personal tokens run out

## Question

The PRD asks for "scoped, expiring tokens" on every write an agent can make. Agent tokens (decision 0030) run out on
the day they were made for, at most a year on, but the token `weft login` keeps (decision 0013) worked for as long as
its person stayed a member: a laptop lost or a `credentials.json` copied years ago still acted for them. How long should
a person's own token work, what happens to the ones already made, and how does someone learn theirs has run out?

## Decision

- A token `weft login` makes works for 90 days from when it was made, and acts for its person while they are a member,
  as before. Then it stops on its next request, as a revoked one does, and the CLI's answer (exit code 4) says to run
  `weft login`, which makes a new one. A browser's session stays 12 hours.
- `weft login` says how long the token it kept works for. `weft tokens list`, the API's `tokens.list` and the
  dashboard's tokens show each token's last day, a person's own as an agent's.
- Every token has the day it stops, kept with it. A token made by `weft login` before this release works for 90 days
  from when it was made, and for at least 30 days from the release, so nobody's CLI stops without the chance to sign
  in again.
- 90 days, not less: someone who deploys from a laptop now and then should not sign in more often than a quarter.
  Anything shorter-lived is an agent token, which takes `--days`.

## Consequences

- An agent token's last day moves from its grant to the token itself; nothing about what agent tokens reach or for how
  long changes.
- A control plane one release behind, during a rolling update, reads a personal token's row as before (it never looks
  at its last day) and so lets a run-out token in until it is replaced; one of this release reads a personal token
  written by the older one as working 90 days from when it was made.
- The token does not renew itself on use: a request never writes, and someone who signs in once a quarter knows when.
