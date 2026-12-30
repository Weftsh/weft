# 2431: A demo team answers from samples in code, and is refused every operation nobody listed

Date: 2026-12-30. Status: accepted. Issue #2431, of epic #2430. Beside 0013, 0042, 0184, 0241 and 0259.

## Question

Somebody without a GitHub account is to see what Weft does: a visitor, or the reviewer of an MCP marketplace. What do
they look at, how does a request act for it, and what keeps it from reaching a real team?

## Decision

1. **There is one demo team, `demo`, of made-up sample data, and nothing in it can be changed.** It says so itself, in
   the field `demo` of `auth.whoami`. It names no person, sends no mail and has no plan. Its apps are under
   `weft-demo.example`, a domain nobody can have (RFC 2606), never under the control plane's own.
2. **It is off unless the operator turns it on** (`WEFT_DEMO=1`). Without it, its cookie is a session that is over: 401.
3. **The samples are in code, not in the database.** Each is made from the request and the time alone. So they are never
   out of date, there is nothing to seed, migrate or set back, and the contract's own types hold their shape.
4. **The cookie is no secret.** A browser is in the demo when its sign-in cookie's value starts with `demo_`, which no
   session of Weft's does (they start with `wbt_`). Anyone may make one up, as there is nothing behind it: whoever sends
   it is answered what everybody is. It is the cookie a sign-in sets, so a browser is in the demo or signed in, never
   both. A bearer token wins over it, as over any session.
5. **Nothing of the demo reaches a store.** The caller is one of its own, `Caller::Demo`, answered where the token is
   checked, before the idempotency keys, the analytics, the activity log and every handler. So no fault in a handler can
   show it another team, and no visitor can fill a table. Should one ever come further in, the check on scopes refuses
   it.
6. **It is refused every operation nobody listed.** `weft_contracts::demo` is the list, as `read_only` is for a client
   that only reads (0241): a new operation is out until somebody adds it, with a sample. Tests hold that each one listed
   is a read that hands out no secret, and ask every operation in the contract. The refusal says that this is the demo,
   what the operation does, and where to sign in with GitHub.
7. **A route that is no operation takes the cookie for nobody**: the one a folder's archive is sent to, the feedback
   form, and the pages of signing in, joining a team and letting a client in. Those that look a session up look this one
   up as any made-up one, and find none.
8. **It is held to 300 requests a minute from each address** (429 with `Retry-After`), what it refuses counted too. A
   team's limit (0184) would be all its visitors' together, so that one of them could keep the others out.

## Not chosen

- **A real team with samples in the database.** It needs seeding and setting back, goes out of date, and each handler
  would have to be right for the demo to stay apart from the other teams.
- **A sign-in for the demo**, with a session that is kept. It would write a row for each visitor, to guard nothing.
