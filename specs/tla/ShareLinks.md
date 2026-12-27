# `ShareLinks.tla`

## What it models

Stopping one share link (decision 0186; `crates/domain/src/access.rs`, `bins/router/src/preview.rs`): a link the control
plane signed and each router checks alone, a person revoking it at any time, a router reading the routing table at any
time, the control plane listing the link among the project's revoked links as its own clock reads, a visitor bringing
the link at any time, and the two clocks differing by up to a bound

## What was checked

**Yes**, every CI run that touches a spec: every state of `ShareLinksMC` (114 of them: a link that runs out at 3, clocks
two apart), with liveness: a router that has read a table built after the revocation never lets the link in again,
whatever either clock reads, and every revocation reaches the router. Two shortcuts must break: a table that drops a
revoked link once the control plane's clock says it has run out (a router whose clock is behind lets it in again), and
routers that read no list, as share links were before (decision 0020)

## What `ShareLinks` claims

- `RevokedRefused`: once a router has read a routing table built after a link was revoked, it never lets the link in
  again, whatever either clock reads.
- `RevocationArrives`: a revocation reaches the router.

The control plane lists a revoked link in each table it builds until its own clock reads a day after the link runs out;
a router lets a link in while its own clock reads under the link's end and the table it holds does not list it. The
model holds while the time a revoked link stays listed (`Keep`) is at least the most the clocks differ (`Skew`): with
`Keep` 1 and `Skew` 2 it breaks. `ShareLinksMC.must-fail-prompt.cfg` drops a revoked link from the table once the
control plane's clock passes its end: a router whose clock is behind reads the next table, finds the link no longer
listed and still good by its own clock, and lets it in. `ShareLinksMC.must-fail-stateless.cfg` keeps no list, as share
links were before: a revoked link opens the preview until it runs out. Not modelled: more than one link or router
(each link and router is judged alone, by its id and its own table), and the signature, which the router checks
before it asks the domain whether the link is revoked.
