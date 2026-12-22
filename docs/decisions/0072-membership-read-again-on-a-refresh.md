# 0072: GitHub membership read again on a refresh, every hour

Date: 2026-12-05. Status: accepted.

## Question

The PRD: "GitHub org and team membership is checked at sign-in and re-checked on every session refresh, so someone
removed from the org loses access within one refresh window." Until now the organisations and teams GitHub listed
were read once, at sign-in, kept with the control-plane session for its 12 hours (decision 0013), and copied into
every preview grant, which ran to the end of that session (decision 0014). Someone removed from a GitHub
organisation kept opening previews that a policy opens to the organisation for up to 12 hours. Removal from the
team was already seen within seconds (the router checks members from its routing table, `specs/tla/AuthSession.tla`);
GitHub tells nobody when someone leaves an organisation. What is a refresh, how long is its window, and what reads
GitHub again?

## Decision

- **The refresh window is one hour** (`REFRESH_WINDOW` in `crates/domain/src/account.rs`). What GitHub said of
  someone's organisations and teams counts for an hour after it was read, and no longer.
- **A refresh is signing in with GitHub again.** A control-plane session is never extended, so when GitHub was read
  is the session's start: `read_at = until - SESSION_LENGTH`. Past `refresh_by() = min(read_at + 1 h, until)` the
  session is stale for previews: `/v1/auth/preview` treats it as signed out and sends the browser through GitHub's
  sign-in, which, for someone who has authorised Weft already, comes straight back with a code and no page to click.
  The callback reads the organisations and teams afresh, and the new session replaces the browser's old one, which
  ends then, so a copied old cookie opens nothing.
- **A grant runs out when its session's reading does**: its expiry is `refresh_by()`, not the end of the session.
  The router still decides every request alone, from the grant, with no call out; when the grant runs out it sends
  the browser to `/v1/auth/preview` as it always has, and that is the refresh.
- **What is open when a grant runs out stays open** (added 21 December 2026). A WebSocket, or an answer that does not
  say its length, a stream of events among them (decision 0186), is judged again as the routing table changes, by the
  policy and members as they are then and the grant as it was when it let the request in: a grant is renewed only by a
  page load, so closing at its hour would cut a page that sits open. So someone removed from a GitHub organisation
  keeps what they have open until they close it; someone removed from the Weft team, or turned away by a changed
  policy, is cut off within seconds.
- **The control-plane session keeps its 12 hours** for the dashboard, the CLI's browser sign-in and the API, where
  what counts is membership of the Weft team, checked on every request. Only what is read from GitHub expires
  hourly.

## Why

- Re-reading from the browser's own trip through GitHub stores no GitHub token: Weft keeps none today (decision 0013),
  and a stored token would be one more secret to seal, rotate and lose. A trip that returns at once costs a person
  nothing they see on a page load.
- Grants already expire and are already renewed through `/v1/auth/preview`, so the router does not change, and stays
  free of any call to GitHub or the control plane on a request.
- `specs/tla/MembershipRefresh.tla` holds it: someone who leaves the organisation is let in no more once a window has
  passed. Two versions must break: grants that last as long as the session (the code before this decision), and
  grants that are short but signed from whatever the session read at sign-in.

## Consequences

- Someone removed from a GitHub organisation, or a team within it, loses previews opened to it within an hour.
- Every hour, a browser on a preview takes one more trip through GitHub on its next page load. A request made from a
  page's script after the grant ran out gets the 401 any request without a session gets, until the next page load
  goes through GitHub; before this decision that happened once in 12 hours.
- Someone who has revoked Weft's authorisation on GitHub, or whose organisation has since restricted third-party
  access, is asked by GitHub again, as at a first sign-in.
