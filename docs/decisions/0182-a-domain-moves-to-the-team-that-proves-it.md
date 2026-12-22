# 0182: A custom domain another team holds moves to the team that proves it owns it

Date: 2026-12-11. Status: accepted. Adds to decisions 0041 (a team owns its projects and nothing is shared between
teams), 0064 (the one record a custom domain needs) and 0098 (custom domains checked from outside).

## Question

A custom domain belongs to one project, and the first project to add a name holds it: `weft domains add` asks for no
proof that whoever adds it owns it (threat model, gap 14). On a control plane many teams share, that lets one team
add a name another team owns and keep it until it removes it. It takes nothing over: the owner's DNS leads to the
owner's servers, a router serves only its own team's apps, and no authority issues the squatter a certificate for a
name whose HTTP-01 challenge reaches someone else's server. But the owner cannot add the domain to its own project,
so production never answers on it. How does the owner get its domain back without asking an operator, and without
making every first add harder than the PRD's "add domain, make one DNS record, live"?

## Decision

- **A free domain is added as before**: the first project to add it holds it, and the one record it needs to reach
  production is shown (decision 0064). Nothing more is asked for, so the PRD's flow is unchanged for every domain
  nobody else holds, which is nearly all of them.
- **A domain another project of the same team holds is refused as before**: "remove it there first". Moving it inside
  a team is a person's choice, made by removing it from one project and adding it to the other.
- **A domain another team's project holds moves to the team that proves it owns the domain in DNS**:
  - The add is refused with exit code 6 and the TXT record that proves it: named `_weft.<domain>`, with the value
    `weft-verify=<32 hex characters>`, the first 16 bytes of an HMAC-SHA256 of the team's id and the domain under a
    key derived from the control plane's secret key for `weft domain proof v1` (`weft_domain::domain_proof`). The
    value is the same each time the same team adds the same domain, so the record is made once; it names no team;
    and another team's record proves nothing for this one.
  - Added again with the record in place, the domain moves to this project, by one compare-and-set from the project
    that held it (`TellsOfDomains::move_to`): when it changed hands in between (removed, or taken by a third team's
    proof), the add reads again, three times at most. The other team's activity log says the domain moved to another
    team's project, which proved in DNS that the domain is its, and never names that team or project. Changed 22
    December 2026: the move and that entry are one write, both or neither. Written after, a failure between the two left
    the domain moved and the team it left without a word, since adding it again finds it there already. Where the team
    cannot be told, the domain stays where it is and the add says that it did not happen.
  - The record is read from DNS as the domain checks read it (decision 0098), from the resolver the control plane is
    given (`WEFT_DOMAIN_RESOLVER`, or the system's), with TXT asked as A and AAAA are (`DomainResolver::txt`). DNS
    that gives no answer either way leaves the domain where it is, and says why.
  - The record is needed only for the move. Once the domain is in the team's project it may be removed from DNS.
- **What a move does to traffic.** The old team's servers drop the domain from their routing tables at their next
  refresh, and the new team's add it; the new team's router gets its own certificate by HTTP-01 when the domain's DNS
  leads to it, as for any domain added. The old team's production stops answering on the name, which its DNS never
  led to.

## Why

- **Proof only where there is a dispute.** Asking every first add for a TXT record as well as the record that reaches
  production would double the DNS work of every custom domain to stop a squatting that takes nothing over. How Vercel
  settles the same dispute was not read for this decision (vercel.com does not resolve where it was written), so
  nothing here copies it.
- **DNS is the proof that matters.** Whoever can publish records at the domain can point it anywhere already, so a
  record there is exactly as strong as the claim it settles. The HMAC binds the record to one team, so a record a
  domain's owner publishes for its own team cannot be used by a squatter, and the record says nothing about who
  asked.
- **A compare-and-set from the project read, and removes by project.** `specs/tla/DomainProof.tla` models the owner's
  add against a squatter that adds and removes the domain, with removes that arrive late. Once the owner is told the
  domain is its, it stays its (`Kept`), and the owner's add ends with the domain its own however the squatter moves
  (`OwnerGetsIt`). A remove that takes the domain from whichever project holds it (`must-fail-byname`: the squatter's
  late remove takes it from the owner), a move that does not compare the project it read (`must-fail-blind`: it says
  the domain moved when the squatter's remove had already freed it) and a move with no proof read
  (`must-fail-trusting`) each break `Kept`.

## Consequences

- A team that holds a domain can lose it to a team that publishes a record at the domain's DNS. That is the point: the
  domain's DNS decides. Two teams whose records the DNS both publishes can each move it in turn; the owner of the DNS
  ends that by removing the record it does not want.
- After the control plane's secret key is changed (decision 0176), the record a team is shown for a domain changes.
  A record made before the change and not yet used is shown again, new, at the next add.
- On a control plane one team uses (most self-hosted installs), nothing changes: a domain another project holds is
  always the same team's.
- Not done: proving a whole zone at once. Each name is proved on its own, at `_weft.<name>`.
