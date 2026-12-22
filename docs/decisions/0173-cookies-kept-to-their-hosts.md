# 0173: Weft's cookies are kept to their hosts, and previews say how far theirs reach

Date: 2026-12-10. Status: accepted.

## Question

The PRD's zero-trust previews: "Previews live on their own domain, registered on the Public Suffix List; no wildcard
parent-domain cookies." A browser lets a page set a cookie for any domain above it, short of a public suffix. So
every host under one registrable domain can set a cookie that the others are sent.

Weft never sets a cookie with a `Domain` attribute. It cannot stop an app from setting one, from a header or from
script. Previews run code from any branch: a pull request from anyone the team takes them from.

A self-hosted install puts previews at `preview.<domain>`, under the apps' domain, which shares a site with every
app. The default `<address>.sslip.io` shares one with everyone on sslip.io. And `self-host.sh` wrote
`WEFT_PREVIEWS_DOMAIN=preview.<domain>` on every run, dropping a domain the operator had chosen.

So a script on any app could set `weft_preview`, `weft_share` or `weft_bypass` for the parent domain, and a preview's
router would read it. If the control plane shared the site, the script could set `weft_session` or `weft_oauth`
too: the dashboard would then run on a session the attacker chose, which signs the victim in as the attacker. What
keeps these apart where the domains cannot be?

## Decision

- **Weft's own cookies go by `__Host-` names over HTTPS.**
  - The cookies are:
    - the router's: `__Host-weft_preview`, `__Host-weft_pending`, `__Host-weft_share` and `__Host-weft_bypass`;
    - the control plane's: `__Host-weft_session` and `__Host-weft_oauth`.
  - A browser takes a `__Host-` cookie only from the host itself: over HTTPS, `Secure`, `Path=/` and no `Domain`. No
    sibling, app or preview can set or replace one, whatever the domains.
  - A Weft program reads only that name. A plain `weft_preview` a sibling set is never read.
  - The router still removes both forms from what it passes to an app.
    Changed 21 December 2026: the router and the control plane find a cookie among bytes. Another cookie that is not
    ASCII, which any page may set, no longer hides every one beside it, from Weft or from the app.
  - Over plain HTTP, where a browser refuses the prefix, the names stay as they were. That is a development set-up,
    and its cookies are not `Secure` either.
  - The verifier's cookie, `weft_pending`, moves from `Path=/.weft` to `Path=/`, as the prefix requires.
- **Signed-in browsers sign in once more.** Once a router or control plane runs this release, a browser's old cookie
  is not read. Whoever was signed in to a preview or the dashboard over HTTPS signs in again, once. Reading the old
  name for a while would keep open the hole this closes.
- **The control plane says how far a preview's cookies reach**, in a line as it starts. It counts sites by the Public
  Suffix List, as a browser does (`weft_domain::PreviewSite`):
  - **The previews domain is on the list**, as the hosted one is to be: each preview's cookies stay its own.
  - **A domain of its own, not on the list**: one preview's script can set cookies the other previews are sent.
    Weft's own cookies stay with their hosts.
  - **The same site as the apps' domain or the control plane's host**: cookies reach between them both ways. The line
    names `WEFT_PREVIEWS_DOMAIN`.
- **`self-host.sh` keeps the previews domain it is given, or the one it kept.** The default is still
  `preview.<domain>`, which needs no more DNS. `docs/self-hosting.md` says how to give previews a domain of their own,
  and how to put it on the Public Suffix List.
- **What this does not do**: rewrite an app's own `Set-Cookie`. A script can set the same cookie, so dropping the
  header would guard half the way and look like the whole. An app's cookies between previews are kept apart only by
  the Public Suffix List, as on Vercel, whose `vercel.app` is on it.

## Tested

- `weft_domain::cookie_site`'s tests:
  - the `__Host-` name over HTTPS and the bare name over HTTP;
  - sites counted by the list: its private part, addresses, and a top-level domain it lacks;
  - names under sslip.io, self-hosting's default, all one site: sslip.io is not on the list;
  - which domains are on the list;
  - each of the three standings, and the line it gives.
- The router's `cookies_tests.rs`, each over HTTPS: a real session, verifier, share link or bypass token under the
  plain name, as a script on a sibling host would set it for the whole domain, opens nothing, and the same under the
  `__Host-` name does; what the router sets is `Secure`, `Path=/` and has no `Domain`; an app is sent neither name.
  With the router back on the plain names, the three that try the attack fail.
- The smoke test's grant cookie by either name never reaches an app (`serve_smoke_tests.rs`), and a bypass cookie set
  over HTTPS opens the preview over HTTPS (`serve_bypass_tests.rs`).
- The control plane's `cookies.rs` and `sign_in_tests.rs`: over HTTPS, a session of an attacker's own under the plain
  name sends the browser to sign in, and under the `__Host-` name signs it in; the OAuth cookie is `__Host-weft_oauth`
  at `Path=/`. Both fail with the plain names back.
- `install_tests.rs`: `self-host.sh` keeps a previews domain it was given, or kept, across runs and changes of the
  apps' domain, and previews under the apps' domain follow it when it changes; a new `WEFT_PREVIEWS_DOMAIN` wins.
- `cookie_reach.rs`: the line the control plane says for previews under the apps' domain, beside its own host on
  another port, on a domain of their own and on a public suffix.
