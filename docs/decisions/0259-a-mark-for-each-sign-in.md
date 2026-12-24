# 0259: A browser is given a mark for each sign-in, and keeps answers under it alone

Date: 2026-12-24. Status: accepted. Issue #413, of epic #398. It adds to 0013 and 0042.

## Question

The dashboard is to draw a page seen before at once, from what the browser kept of its last answers. So its scripts must
know, before anything has answered, whether this browser is signed in, and whether it is the sign-in the answers were
kept under. The session's cookie is `HttpOnly`, and stays so. What may a script read instead, and what holds for it?

## Decision

- **A second cookie, `weft_mark`**, beside the session's: `__Host-` and `Secure` over HTTPS, `Path=/`, `SameSite=Lax`,
  for as long as the session's, and not `HttpOnly`.
- **Its value is the token port's digest (SHA-256) of the session's token under a label**, `weft_mark of <token>`. The
  token is 256 random bits, so neither it nor the digest the database keeps, which has no label, can be worked out from
  the mark, and no two sign-ins have the same.
- **It opens nothing.** Nothing in the control plane reads it.
- **Only a sign-in sets it**, also when the same person signs in again. No answer sets one that is missing or puts a
  wrong one right: that answer may come after its person signed out, their mark is back, and the browser draws what was
  kept of theirs.
- **Signing out clears it, and so does `auth.whoami` when it answers 401**: the session is over, or there is none. That
  answer may come late and clear the mark of somebody who signed in since. They lose what is kept, and see nobody
  else's. A 403 leaves it: the session is there, its person on no team.
- **An answer to a bearer token sets and clears nothing**, nor does anything but a `GET` of `/v1/me`: a form on another
  site comes without the session's cookie, and could have the mark of a signed-in browser cleared.
- **What a browser keeps, it keeps under the mark**, never under a login, and removes what is under any other mark, or
  all of it where there is no mark. The rules, for the control plane and for the dashboard, are in `specs/README.md`,
  "What `KeptAnswers` claims".

A browser signed in before this has no mark until its next sign-in, 12 hours away at most. It keeps nothing until then.

## Every answer to a session names its team (#705)

A person can be moved to another team while an answer is on its way, so a page cannot tell from the last `auth.whoami`
whose answer it holds. The answer says so itself.

- **The header is `x-weft-team`**, with the id `auth.whoami` gives as `team`. The token check sets it, from the team it
  let the call through for, so it is on a refusal and a failure too, and on an answer given again for an
  `Idempotency-Key`, which is kept without it.
- **Who gets it: a browser's session whose team is known.** Not a bearer token, a 401, a 403 to somebody on no team, a
  sign-in page, a server's agent or MCP. Nor a change from another site's page: it is refused before anybody looks whose
  session it is.
- **It tells nobody anything new.** The same browser is told the same id by `auth.whoami`. Another site's page cannot
  read it: the control plane lets no other origin read its answers.
- **It decides nothing.** On a request the header is not read.

## Other ways

- **An id made at random for each sign-in, kept with the session.** It would do the same, for a column and a read more.
- **The login, or a digest of it.** Someone who signs out and in again would be drawn what was kept before.
- **Clear what is kept in the tab that signs out.** Another tab may write just after it, and that stays for good.

## Evidence

- The model `specs/tla/KeptAnswers.tla` (#412): `must-fail-mended`, `must-fail-login` and `must-fail-signer` are the
  ways above that break it.
- `bins/control-plane/src/http/mark_tests.rs` holds the control plane to its side, and `team_named_tests.rs` beside it to
  the team's name. `must-fail-guessed` is what goes wrong without it.
