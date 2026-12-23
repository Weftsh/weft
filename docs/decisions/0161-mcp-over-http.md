# 0161: MCP is served by the control plane too, over HTTP, signed in with OAuth to a local callback

Date: 2026-12-09. Status: accepted.

## Question

The PRD ("Agent-first surface"): "MCP tools mirror the CLI ..., served from the Rust API (or mcp-handler in the
dashboard; open question), OAuth with a local callback." Weft served MCP only from the CLI, `weft mcp` over stdin and
stdout (decision 0008), signed in by `weft login`. An agent had to have the `weft` binary on its machine; an MCP
client that connects to a server by its address had nothing to connect to. Where is MCP served, and how does a client
sign in?

## Decision

- **The control plane serves MCP at `/v1/mcp`**, over MCP's Streamable HTTP transport:
  - Each JSON-RPC message is a POST, answered as JSON (`application/json`). A notification gets `202 Accepted`.
  - It offers no event stream (a GET is `405`) and keeps no session. Every message stands alone, so any control plane
    behind a load balancer can answer it.
  - The tools are the same as `weft mcp`'s, from the same code (`weft_contracts::mcp`): one per operation, with the
    same inputs and the same refusals.
  - *Changed 21 December 2026:* a message is at most 512 KB, room for the longest variable or job payload as JSON
    writes it at its longest, and is read only once its `Origin` and its token are good. It was kept whole, up to axum's
    2 MB, for whoever sent it.
  - A tool's call runs through the control plane's own API routes in process, with the caller's token. It is held to
    everything the same HTTP request is: the token check, an agent token's scope, idempotency keys, the activity log
    and analytics.
  - `initialize` answers in the version the client asks for when it is one this server speaks (2025-03-26,
    2025-06-18, 2025-11-25), and otherwise in 2025-06-18; `weft mcp` answers the same way.
  - `weft mcp` stays, for a client that runs commands.
- **Another site's page gets nothing.** A request whose `Origin` is not the control plane's own is answered `403`
  before anything else. This is MCP's guard against DNS rebinding.
- **A bearer token, never a cookie.**
  - `/v1/mcp` takes `Authorization: Bearer` with any token the API takes: a personal token, an agent token, or the
    operator's.
  - With none, or one the API refuses, it answers `401` with
    `WWW-Authenticate: Bearer resource_metadata="<control plane>/.well-known/oauth-protected-resource/v1/mcp"`. A
    refused token adds `error="invalid_token"`. This header is how an MCP client finds where to sign in.
  - A browser's session is not taken there, so no page elsewhere can make a signed-in browser call a tool.
- **OAuth 2.1 with PKCE, as MCP's authorization spec asks, with the control plane as its own authorization server.**
  - **Discovery.** `/.well-known/oauth-protected-resource` (and the same path ending `/v1/mcp`) names the resource
    and the authorization server. `/.well-known/oauth-authorization-server` names the endpoints: authorization code
    only, `S256` only, public clients only (`token_endpoint_auth_method` `none`).
  - **Registration** (`POST /oauth/register`, RFC 7591) takes a client's name and its redirect URIs, and stores
    nothing: the client id carries them (`wmc1.` and then base64url), so registering costs no storage and any control
    plane reads it. Each id is checked again whenever it is used.
  - **Redirects go to the person's own machine only.**
    - A redirect URI must be RFC 8252's loopback redirect: `http://127.0.0.1/…` or `http://localhost/…`, with a path
      of plain characters and percent escapes, and no query or fragment.
    - `[::1]` is refused: the consent page's Content-Security-Policy cannot name it.
    - A client registers with or without a port. At each sign-in it may ask for any port from 1024 under a redirect
      it registered (RFC 8252, section 7.3).
    - A registration's other redirects are dropped. VS Code, for one, lists a web redirect beside its loopback ones.
      A registration with no loopback redirect is refused.
    - So the code goes back to a program on the person's own machine, as `weft login`'s token does (decision 0013).
      A client that needs a web redirect, such as an AI product's own servers, is a later decision with its own
      threat model.
  - **Authorization** (`GET /oauth/authorize`):
    - It signs the person in with GitHub first if they are not signed in.
    - It then asks them, on the control plane's own page, whether the client may act as them on their team, with a
      token of its own for 90 days. The page shows the client by the name it gave and the port on their machine it
      listens on.
    - Allowing is a POST from that page. The session cookie (`SameSite=Lax`) and an `Origin` check mean only this
      control plane's own pages can send it.
    - The page's own policy lets its form send the browser on to that one origin (`form-action 'self'
      http://127.0.0.1:<port>`), as the CLI's sign-in page does since decision 0120's amendment.
    - A client id or redirect that does not check out is shown as an error page and never redirected to. Anything
      else wrong goes back to the client as OAuth's `error`, with its `state`. So does a person who says no or is not
      a member (`access_denied`).
  - **The trip through GitHub.** While the person signs in, the authorization rides through GitHub in the sign-in
    cookie, which a browser keeps only up to 4096 bytes.
    - Only the authorization's checked fields ride, rebuilt from what was checked. Whatever else a client put in its
      query stays behind.
    - The sign-in cookie now keeps where to go back to, and the site's attribution, in base64url where it doubled
      them in hex.
    - So the largest sign-in a client may ask for fits, and a test tries it: a 64-character name, four 128-character
      redirects, a 256-character `state`, and 3000 more characters of query.
    - A sign-in started before the change and finished after it lands on the signed-in page, not where it was going:
      the old cookie no longer reads.
  - **The code** is sealed (XChaCha20-Poly1305, under the control plane's key, bound to its purpose) with everything
    it was issued for: the client id, the redirect URI, the PKCE challenge, the person and their team, and when it was
    issued.
    - It runs out after 60 seconds.
    - It is used once: its nonce is taken in the idempotency store, insert-if-absent, so a code sent twice is refused
      on any control plane.
  - **The token** (`POST /oauth/token`) is given only for the code's own client id and redirect URI, with the verifier
    whose SHA-256 is the challenge.
    - It is a personal token, exactly what `weft login` gets (decision 0066): 90 days, listed with the person's other
      tokens, and revoked the same way. It is refused once they leave the team.
    - *Added 21 December 2026:* it is kept with the name the client gave itself. A person with two clients and a CLI saw
      three tokens alike and could not tell which to revoke, and the activity log wrote what a client did as the person's own.
      The list now says `"Claude Code" (MCP client)`, and the log `octocat, through "Claude Code" (tok_12)`; the name is the
      client's claim, so it is always quoted and escaped. Making a personal token, for a client or for `weft login`, is written
      in the activity log with its id: neither is an operation, so nothing wrote it before (0190).
    - *Added 21 December 2026:* the token's answer says its `scope`, `team`: all that the member can do. A client that asked for
      less was not told that it held more (RFC 6749, section 5.1). Letting a person give a client less, one project's previews
      say, stays open: an agent token does it today.
    - The answer is `no-store`.
    - There is no refresh token: a client signs in again when its token runs out.

## Consequences

- An MCP client that speaks Streamable HTTP and OAuth connects with no `weft` binary and no token copied by hand.
  Claude Code's `claude mcp add --transport http weft <control plane>/v1/mcp` is one; others work the same way. The
  client opens the browser, the person allows it, and the tools are there.
- A client given a token by hand (`Authorization: Bearer`) connects with no OAuth at all, so CI and agents with an
  agent token use the same endpoint.
- The control plane answers `/.well-known/…` and `/oauth/…` for anyone, as it answers `/healthz`. None of them reads
  or writes a store, except the token endpoint (one insert-if-absent, one token) and the consent page's answer (the
  member's team).

## Changed 22 December 2026: a revision after these is served beside them

Decision 0238 serves MCP's revision 2026-07-28, which has no `initialize`, at the same addresses. What this decision says
of `initialize` and its versions is what a client of 2025-11-25 and before is still answered.

Decision 0241 answers what this one left open: a code may go to two pages on the web too, and a person may let a client in
to read alone.

## Changed 23 December 2026: full access is confirmed at GitHub

A browser's session says who somebody was when it was made, not who sits there now, and a script that runs on a page of
the dashboard has it too. "Do everything you can" gave either a client a token good for 90 days. Now "Allow" with that
choice goes through GitHub, however lately the browser signed in, as `weft login` does (decision 0013, "`weft login` is
confirmed at GitHub"). It is the same code, `asked_at_github.rs`.

- **What was on the page is sealed** (`ClientAsked`): the client id, the redirect, the challenge, the client's `state`, the
  resource and what the person chose. When the browser is back, it is checked again as it was for the page.
- **When GitHub names the account that pressed "Allow"**, the client gets its code with its own `state`, and exchanges it
  as before.
- **Somebody else, a return after ten minutes or a second one, and anything changed on the way** get a page that says why
  and to start again from the program. The client is sent nothing.
- **A person who left the team meanwhile**: the client gets `access_denied`, as one who was on no team when they pressed
  "Allow" does.
- **The code is in no page of ours.** While the browser goes on, its cookie keeps what the code is for, sealed, and the code
  itself is sealed only in the redirect to the client. Sealed twice, the largest would not fit the 4096 bytes a browser
  keeps. Taking that cookie twice gives the same code, which is exchanged once.

Reading, of every project or of some, and "Deny" answer at once, as before: a client that reads changes nothing and is
shown no variable (decision 0241).

The order, and what goes wrong without each part of it, is `specs/tla/AskedAtGitHub.tla`, where this is one of the kinds of
request. `oauth_github_tests.rs` tries its broken versions on this request. What decision 0013 leaves open is open here
too. A person who is signed out goes to GitHub twice: to sign in, and to confirm.
