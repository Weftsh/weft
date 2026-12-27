# `EdgeGivenBack.tla`

## What it models

When a team's edge address is let go (decision 0086), given back as edge mode is turned off or left with the last server
that carried it: the names pass reading whether the names belong at the address and publishing where they point, the
publisher out of reach at any moment, resolvers that go on answering what they last read, the last server going quiet,
coming back and retired while another takes the address over and fails, and the edge's own pass giving the address back

## What was checked

**Yes**, every CI run that touches a spec: every state of `EdgeGivenBackMC` (3,234) and of `EdgeGivenBackUnpublishedMC`
(438: a control plane that publishes no names), with liveness. Four naive versions must break: one that gives the
address back two minutes after it was turned off whatever became of the names, one that waits for a names pass where
none runs, one that destroys the last server as soon as none holds the address, and a names pass that records of the
edge as it finds it what it saw of the edge as it read it

## What `EdgeGivenBack` claims

- `NobodySentToAStranger`: once the address was given back, for the provider to hand to another customer, no name Weft
  publishes is at it and no resolver remembers one that was. `EdgeGivenBackMC.must-fail-timer.cfg` gives it back two TTLs
  after edge mode was turned off, whatever became of the names.
- `NobodyCutOff`: the last server that carried the address is not destroyed while a name, published or remembered, leads
  a visitor to it. `EdgeGivenBackMC.must-fail-atonce.cfg` destroys it as soon as no server holds the address.
- `GivenBackInTheEnd`, `LastGoesInTheEnd`: an address turned off is given back, and the last server destroyed, so
  neither is billed for ever. `EdgeGivenBackUnpublishedMC.must-fail-waits.cfg` waits for a names pass on a control plane
  that runs none.

The two TTLs run from the first names pass that finished having read the edge with no name belonging at its address:
turned off, or held by no server. It records that only of the edge as it read it, and every change of the edge forgets
it: `EdgeGivenBackMC.must-fail-unfenced.cfg` records it of the edge it finds as it ends, which a server took meanwhile
and which was then turned off, with the names at its address. One pass runs at a time here: that another control plane's
older pass is put right by the next is `Names.tla`'s, within the first of the two TTLs.
