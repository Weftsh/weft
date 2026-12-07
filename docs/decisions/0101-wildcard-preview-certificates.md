# 0101: A wildcard certificate for previews, proved by DNS-01 through the control plane

Date: 2026-12-07. Status: accepted.

## Question

The PRD: "Certs are issued on the server: the control plane answers DNS-01 challenges for wildcard preview certs, so
no DNS credentials leave us; custom domains use HTTP-01." Until now every host, previews included, got a certificate
of its own by HTTP-01 (decision 0018). A new preview's address was handed out (`https://…`, in the pull request's
comment) before its server had a certificate for it, so for the first minute or so it got no TLS handshake, and every
preview cost the authority an issuance. Which servers get a wildcard, how the challenge is answered, and what happens
when several servers prove the same name at once?

## Decision

- **A server's router asks for one certificate for `*.<previews domain>`, proved by DNS-01**, and serves every
  preview with it from the moment the preview's route reaches the server: no issuance, no wait. Production names and
  custom domains keep HTTP-01, one host at a time.
- **The control plane answers the challenge with the DNS it already publishes** (decision 0050): its own name server,
  or the operator's Cloudflare or Route 53 zones. The router hands its value to its agent over the agent's socket; the
  agent sends it to the control plane (`PUT /v1/agent/challenges`, its own token); the control plane stores it under a
  lease of ten minutes and answers once its own publisher has it, and a second more, so the other control planes,
  told of the change, publish it too. The router then has the authority check it, and takes its value back out
  (`DELETE`), whatever the authority said. No DNS credential reaches a server.
- **Several servers prove the same name, `_acme-challenge.<previews domain>`, each with a value of its own**, side by
  side, as ACME allows (RFC 8555, section 8.4). The names pass (`crates/application/src/names.rs`) brings the
  published values to the stored ones by adding and removing one value at a time, never by setting the name's
  values whole: a pass that read the store before a second server stored its value would otherwise take that value
  down while the authority checks it (`specs/tla/DnsChallenges.tla`). The `Dns` port gains the values of challenge
  names beside the addresses of app names; Cloudflare keeps one TXT record per value (marked as Weft's, as its
  A records are), Route 53 a TXT record set changed by one batch that deletes exactly what it read, so a set changed
  meanwhile makes the batch fail and the change is read again, and the name server holds them in memory.
- **Only the operator's own team's servers get it, and only on a control plane closed to sign-up.** A wildcard for a
  previews domain every team shares would let any team's server answer as any other team's previews, which decision
  0041 forbids: nothing is shared between teams. So the control plane offers the wildcard (in the routing table it
  hands each agent) only when it publishes DNS, `WEFT_OPEN_SIGN_UP` is off and `WEFT_PREVIEW_WILDCARD` is not `0`,
  and refuses a challenge from a server of any other team. A control plane open to sign-up, as the hosted one is, gives
  previews a certificate each by HTTP-01, as before: there the previews domain is on the Public Suffix List, which
  makes each preview host a registered domain of its own for Let's Encrypt's limits as well as for cookies.
- **A router that cannot get the wildcard carries on as before.** Until it has one, and if the authority refuses it
  (Let's Encrypt issues at most five certificates a week for the same names, so a sixth server proving the wildcard in
  one week waits), it asks for each preview's certificate by HTTP-01 and asks for the wildcard again an hour later. It
  renews the wildcard 30 days before it runs out, as any certificate, and a wildcard with less than 15 days left
  covers nothing, so a preview gets a certificate of its own rather than one about to run out. A router asks for no
  certificate until its agent has answered its hello: the e2e stack's first run found a router started beside an agent
  not yet listening, whose wildcard then waited an hour while every preview spent a certificate of its own.
- **A test authority issues for names a public one would not.** `WEFT_ACME_ROOT` (a test authority's root) also lets
  the router ask for names under `.localhost` and the other names decision 0018 leaves out, so the e2e stack, whose
  domains are `weft.localhost` and `preview.weft.localhost`, proves its wildcard against a stand-in authority
  (`tools/e2e/acme.mjs`) that checks the value in the control plane's own name server. Let's Encrypt's test
  authority, Pebble, runs the `CertificateAuthority` contract, DNS-01 included, on demand in GitHub Actions
  (`.github/workflows/pebble.yml`), asking DNS of the test, which answers from what it published.
- **An account belongs to its authority.** The router keeps its ACME account in `acme-account.json`; one made at
  another directory (Let's Encrypt's staging, before its production) is no account at this one, so a router whose
  `WEFT_ACME_DIRECTORY` changed makes a new account and keeps it in its place, where it once kept asking the old
  authority.

## What this leaves out

- A wildcard on a control plane open to sign-up. It needs each team's previews under a name of the team's own
  (`<branch>--<project>.<team>.<previews domain>`), so that the wildcard a team's servers prove is theirs alone: a
  change to every preview's address, which is the maintainer's to make.
- Production names under the platform domain keep a certificate each: a wildcard there would cover every team's
  production the same way.
