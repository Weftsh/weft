# `Names.tla`

## What it models

Weft's names in DNS (decision 0050; `crates/application/src/names.rs`): every control plane reconciling the published
zone to the one derived from where apps run, with no lock between them; a pass reading what is published, then where
apps run, then writing each name that differs; apps deployed, moved and removed meanwhile; writes that fail, that
succeed with their answer lost, or that are cut off between a name's mark and its addresses; the zone owner's own
records beside ours

## What was checked

**Yes**, every CI run that touches a spec: every state of `NamesMC` (79,349 of them: one name of ours and one of the
owner's, two places an app can run, two control planes, three changes, two failures), with liveness. Three naive designs
must break: a plane that trusts its own record of what it wrote, a pass that removes every name it does not want, and a
name's mark made after its addresses

## What `Names` claims

- `NeverInvented`: a name points only where its app ran at some time, or nowhere.
- `TheirsUntouched`: a record someone else keeps in the same zone is never changed or removed.
- `Converges`: once apps stop moving, every name ends up pointing where its app runs, and stays there,
  whatever writes failed, lost their answers or were cut off on the way; and Weft's mark is at a name just when a
  record of Weft's is, so nothing is left that a later pass would not know for Weft's.

Not claimed, because it does not hold: that a name never points at an old server. A pass that read where an
app ran before it moved, or before another control plane wrote the newer answer, writes what it read. The
next pass of any plane corrects it, and resolvers keep an answer for a minute
(`RECORD_TTL_SECONDS`) anyway, so DNS was never going to follow a move faster. `NamesMC.must-fail-cached.cfg`
keeps a plane that works from its own record of what it published rather than reading the zone each pass: a
write whose answer was lost leaves a removed app's name pointing at its old server for good, which is the
record a takedown has to remove. `NamesMC.must-fail-unscoped.cfg` keeps a pass that removes every name it
does not want, the zone owner's mail records included. `NamesMC.must-fail-address-first.cfg` keeps the DigitalOcean
publisher as it was, a name's mark made after its addresses and removed before them: cut off between the two, it left
an address no later pass knew for Weft's, pointing at a server for good.
