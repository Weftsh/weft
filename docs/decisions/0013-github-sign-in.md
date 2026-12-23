# 0013: Signing in with GitHub: members, sessions and personal tokens

Date: 2026-12-02. Status: accepted.

## Question

The PRD's core flow starts with "Sign in with GitHub", weft.sh's one call to action is "Deploy with GitHub",
and previews are protected by GitHub sign-in with the project's team members allowed by default. Until now
the API took one admin token (`WEFT_TOKEN`) and acted for one team. Who may sign in, and what does signing in
let them do?

## Decision

- **GitHub is behind a port**, `GitHubSignIn`: the URL that sends a person to GitHub's OAuth app, and who they
  are once they come back (their numeric id, login, organisations and teams, read with the `read:org` scope).
  `weft-adapter-github` implements it over GitHub's web flow and REST API; a fake stands in for tests.
- **Anyone can say who they are; only members act.** Signing in proves an identity. The API answers a signed-in
  person only if their GitHub login is a member of the team, which the operator manages with `weft members
  add|list|remove <login>`. Removing a member stops their sessions and tokens on their next request.
- **Sessions are cookies on the control plane's own host**: a random token (`weft_session`, `HttpOnly`,
  `Secure`, `SameSite=Lax`), kept only as a digest with the identity read at sign-in, for 12 hours.
  (Changed 21 December 2026: one nobody signed out of is forgotten within ten minutes of its end; it stayed for good.)
- **The OAuth `state` is bound to the browser** by a short-lived cookie holding the same random value, so a
  sign-in started elsewhere cannot be finished here (login CSRF).
- **`weft login`** opens the browser at the control plane, which signs the person in if needed and hands a
  personal API token to the CLI's own callback on `127.0.0.1`, with a `state` the CLI chose. The token is kept
  as a digest, belongs to a login, and works only while that login is a member. The CLI stores it in the
  user's config directory, readable by them alone. Changed 21 December 2026: the browser is handed a code, not the
  token. The address on `127.0.0.1` stays in the browser's history, on every device it is synced to, and with it stayed
  a token good for 90 days (decision 0066). The CLI now sends the S256 challenge of a verifier it keeps (PKCE, as an
  MCP client does, decision 0161); the browser takes back a code sealed by the control plane, which works once, for a
  minute, and only with that verifier; and the CLI posts both to `/v1/auth/cli/token` for the token. That route is
  beside the sign-in's pages and is no operation: it takes no credential, and as a tool or a command of its own it
  would have nothing to send. A CLI from before sends no challenge and is still handed the token itself, for one
  release after the one that sends it; a new CLI still takes a token from a control plane from before, with its
  own `state`. A rule of the Rust pack (`secret-in-an-address`, decision 0130) refuses a secret put in a URL's query.
- **`WEFT_TOKEN` stays** as the operator's token: self-hosters bootstrap with it (`weft members add` their own
  login), and automation keeps working.

Changed 21 December 2026 (decision 0219): a member is the GitHub account that first signs in
under the login that was added, by its number, and another account that takes the login later is not. A member whose
login changes is listed under the new one, with their tokens, at their next sign-in. Removing a member forgets their
tokens for that team in the same step, the ones they made for agents included, so adding the login again brings none
back. Where sign-up is open, a login that is added is asked first.

## Why

- A control plane that let any GitHub account in would let a stranger create a project and run its build on
  the operator's servers. Membership closes that until servers belong to teams.
- Cookies and tokens kept as digests: a copy of the database opens nothing, as with bypass tokens (0009).

## What this leaves for later

- Open sign-up, where each new account gets a team of its own: it needs servers and agent tokens scoped to a
  team first, so one team's builds never run on another's servers. That is the hosted product's gate.
- Preview sign-in at the router, which uses the same identity and members (its own decision).
- Organisation and team membership re-read on a session refresh; today it is read at sign-in, and sessions
  last 12 hours. Done in decision 0072: what GitHub says counts for an hour, and a refresh signs in again.

## Changed 21 December 2026: a token file that cannot be read is not an empty one

After a stray character, or a change of owner, `credentials.json` read as holding nothing: `weft logout` said there was
no token to forget while it was still on disk, and the next `weft login` wrote the file anew without every other control
plane's. Only a file that is not there holds no token now. Any other is an error that names the file and the line, never
its words, before a person is sent to sign in.

`weft login` also hears each connection to its port on a thread of its own, and lets go of one that says nothing for ten
seconds. It heard them one after the other, so a browser's spare connection, or any program on the machine, could keep
the browser's answer waiting until the sign-in ran out.

## Changed 22 December 2026: `weft login` is confirmed at GitHub

A browser's session says who somebody was when it was made, not who sits there now, and a script that runs on a page of
the dashboard has it too. "Sign the CLI in" gave either a token good for 90 days. Now the button goes through GitHub,
however lately the browser signed in, and the CLI gets its code only when GitHub names the account that pressed it, by
GitHub's number.

- **What was asked is sealed** (`AskedAtGitHub`): what, who, for which team, until when (ten minutes), a nonce and a PKCE
  verifier. The browser keeps it in a cookie of that request's own, so a second request in another tab, or a sign-in, does
  not take its place.
- **On the return** the control plane opens it, has GitHub name the person, and compares person, time and team. Then it
  takes the nonce, once, looks at time and team again, and answers the CLI. A return that is refused takes nothing, so
  whoever asked can still finish. The session stays as it was, and the page says why and what to do.
- **`prompt=select_account`** has GitHub show its account picker, so the person presses something there. A plain sign-in
  does not ask for it.
- **PKCE ties GitHub's answer to the request.** The `state` alone does not: whoever sits at the browser can put one
  request's `state` beside another's code.
- **GitHub's address is in no page of ours.** The page after the button goes on to `/v1/auth/github/confirm`, which
  redirects. A script could otherwise read the address and open it without the picker, and GitHub sends an account that
  let Weft in before straight back.
- **By pages, not redirects**, to GitHub and back from it: browsers hold a form's redirects to its page's `form-action`
  all the way (decision 0120).
- **The CLI's answer is in no page of ours either.** A script on a dashboard page can read any page of ours in a window it
  opened. So the page after GitHub goes on to `/v1/auth/github/confirmed`, which redirects to `127.0.0.1` with the answer,
  kept sealed until then in the request's own `HttpOnly` cookie. `Cross-Origin-Opener-Policy` would part the two windows
  as well, but browsers heed it only over HTTPS and on the computer itself, and a control plane may be on plain HTTP.

The order, and what goes wrong without each part of it, is `specs/tla/AskedAtGitHub.tla`; `asked_at_github_tests.rs` tries
each of the model's broken versions on the code. A CLI that sends no challenge is held to the same.

What is left open:

- Whoever sits at the browser, and not a script, can take `prompt` or the challenge out of GitHub's address by hand. GitHub
  must still name the account that asked, so they gain nothing over pressing its button there.
- GitHub Enterprise Server's documentation says it does not take PKCE. There the `state` and the person are compared, and
  an answer is not tied to its request.
- GitHub's own page on both parameters could not be opened from where this was built. What it says of them was read from a
  search engine's summary of it, so the first sign-in on weft.sh after the release is worth watching.

A person who is signed out goes to GitHub twice: to sign in, and to confirm.
