# 0059: The app is told who opened it, in a header its server signs; every allow and deny goes in the log

Date: 2026-12-04. Status: accepted.

## Question

The PRD's zero-trust previews say the router "strips its auth cookie before proxying; passes identity as a signed JWT
header; drops client-supplied identity headers", and "every allow and deny written to an access log". The router
already strips its cookies (decision 0014). Who signs the header, and how does an app check it? What does it say,
and when is it sent? What is an allow or a deny, where is the access log kept, and how is it read?

## Decision

- **`x-weft-identity`: a JWT the server signs for each request it lets in by GitHub sign-in.** When the router lets a
  request through because its session names a person the project's policy allows (a preview, or a production that is
  protected, decision 0019), the app is sent that person in `x-weft-identity`: a JWT (RFC 7519) signed with EdDSA
  (Ed25519), its header `{"alg":"EdDSA","kid":…,"typ":"JWT"}`, its claims `iss` `weft`, `sub` `github:<login>`,
  `login`, `aud` the host the request came to, and `iat` and `exp` a minute apart. Nothing more: not the person's
  organisations or teams, which GitHub told Weft for the project's policy and which are no business of the app's. A
  share link or a bypass token names nobody, and a production that is not protected asks nobody, so those requests
  carry no identity, and an app treats a request without the header as anonymous.
- **A visitor's own `x-weft-identity` is dropped on every request**, on every host, protected or not, before the
  build's middleware, its routes or the app see it, so the header an app reads is the server's or none.
- **Signed with a key of the server's own, never the control plane's.** The control plane's grant key signs preview
  grants for every team; a customer server holds only its public half (decision 0014) and must never hold more,
  or one server could open another team's previews. Each server makes its own identity key once, 32 random bytes in
  `<data>/identity-key`, readable by its owner alone, made by whichever of the agent and the router needs it first
  and never replaced (written beside and linked into place, so neither clobbers the other's). The router signs with
  it; the agent gives every app process its public half in `WEFT_IDENTITY_KEY`, a JWK (`{"kty":"OKP","crv":
  "Ed25519","x":…,"kid":…}`, `kid` the first 16 hex digits of the key's SHA-256), so an app checks the header with
  any JWT library, for its own host: `jwtVerify(header, await importJWK(JSON.parse(process.env.WEFT_IDENTITY_KEY)),
  { issuer: "weft", audience: host })` with `jose`. A key that leaks forges identities only for the apps on its own
  server, which runs their code anyway. An app moved to another server is started there with that server's key.
  The key is not served at a URL in v1: an app that fetched it from its own host would trust whatever answered.
- **The access log is the project's log stream, by the minute.** Every decision the router makes on a protected host
  is counted: allowed (a person signed in, a share link, a bypass token, the server's own request: its crons and
  background jobs, decision 0056) or denied (a person the policy refuses, a
  share link, sign-in link or bypass token that does not work, a browser sent to sign in, a program with no session
  or token). Each minute's counts become lines of the project's logs under the process `access`, one per host,
  outcome, person or credential, and address: `allowed octocat (GitHub) from 203.0.113.9 at main--shop.preview.weft.sh:
  14 requests`. A page's thirty files make one line, not thirty, and the stream the app's own output shares (5,000
  lines a project) is not flooded: a router writes at most 200 such lines a minute for each project, and one more
  line counts what it did not itemise. Paths are not logged, as they may carry tokens; addresses are, as a deny is
  about where it came from. `weft logs`, its MCP tool and the dashboard's logs show them with everything else, so
  the access log adds no noun (the PRD's "few nouns").
- **A person the policy keeps out is refused at sign-in, so the control plane logs that one.** The control plane
  makes no grant for someone the project's policy refuses (decision 0014), so no router ever sees them; it writes the
  refusal to the project's logs itself, as `access`: `refused monalisa (GitHub) at main--shop.preview.weft.sh as they
  signed in: the project's policy keeps them out`, once a minute for each person and host, and at most 200 lines a
  minute for a project, in each control plane. It names no address, since a browser reaches the control plane
  through whatever proxies its operator runs, and no revision, since sign-in is for a host. A router logs a person
  it refuses only when their session outlived their place in the policy (a member removed, a rule taken away).
- **Written beside the agent, shipped with the app's logs.** The router keeps the minute in progress in memory and,
  once it ends, writes its lines to `<data>/access/` (one file per minute, written beside and renamed into place).
  The agent sends them with the next batch of logs, the oldest ten minutes a turn, every line as the process
  `access` whatever the file says, and removes each file once the control plane has taken it, so an outage delays
  the lines and loses none; a router that restarts loses the minute in progress, as its metrics do
  (decision 0054). A minute the disk does not take is held in memory and tried again for 15 minutes (21 December
  2026). At most a day of files is kept: a router whose agent is gone that long stops writing more and says so.
- **Production that is not protected decides nothing**, so it logs nothing here: its requests are counted in its
  metrics and its firewall's refusals (decision 0056) answer before any sign-in.

## Consequences

- An app learns who is looking with no SDK and no call out, and a request that reached it some other way (another
  process on the server, a forged header from a visitor) carries no identity it can trust.
- The header is per request and lasts a minute; an app that wants its own session makes one from it.
- Changed 21 December 2026: a visitor's `Connection` header can no longer have it taken off, nor can the build's
  middleware or transforms change it. The build's routes and middleware read a request without it, and a page kept for
  everyone is rendered without it unless its `allowHeader` names it (decision 0223).
- Identity for production's own users (its sign-in, not Weft's) stays the app's: Weft names only the people its
  policy let in.
- The access log is as close to real time as the app's logs, a minute behind at most.
