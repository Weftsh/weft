# `DomainProof.tla`

## What it models

A custom domain another team's project holds, moved to the team that proves in DNS it owns it (decision 0182;
`crates/application/src/domains.rs`, the domain store's `move_to`): the owner's add reading the holder and its proof and
moving the domain by a compare-and-set from the project it read, a squatter adding the domain whenever it is free and
removing it, its removes arriving late

## What was checked

**Yes**, every CI run that touches a spec: every state of `DomainProofMC` (28 of them: the squatter adding or removing
the domain four times), with liveness. Three shortcuts must break: a remove that takes the domain from whichever project
holds it (the squatter's late remove takes it from the owner), a move that does not compare the project it read (the
owner is told the domain is its when the squatter's remove had freed it and nothing moved), and a move for a team whose
proof was never read (the squatter takes it back)

## What `DomainProof` claims

- `Kept`: once the owner's add answers that the domain is its, the domain is in the owner's project from then on: no
  late remove of the squatter's and no add of its takes it away.
- `OwnerGetsIt`: however the squatter adds and removes the domain, the owner's add ends with the domain its own.

The owner's add inserts a free domain; for one another team's project holds, it reads the holder and the proof, and
moves the domain from the project it read by a compare-and-set, reading again when the domain changed hands. A remove
takes the domain from the project that asks only. The squatter's DNS holds no proof for it, so its add takes the domain
only when it is free. `DomainProofMC.must-fail-byname.cfg` removes a domain from whichever project holds it: the
squatter's remove, asked while it held the domain and served after the owner's move, takes the domain from the owner.
`DomainProofMC.must-fail-blind.cfg` moves without comparing: the squatter's remove lands between the owner's read and
its move, nothing is moved, and the owner is told the domain is its. `DomainProofMC.must-fail-trusting.cfg` lets an add
move the domain with no proof read: the squatter takes it back. Not modelled: the proof's value (the owner's DNS holds
its proof, the squatter's holds none), a third team, and a DNS answer that fails, which moves nothing.
