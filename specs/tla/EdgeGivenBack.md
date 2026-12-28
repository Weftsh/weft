# `EdgeGivenBack.tla`

## What it models

When a team's edge address is let go (decision 0086), given back as edge mode is turned off or left with the last server
that carried it: the names pass reading whether the names belong at the address and publishing where they point, the
publisher out of reach at any moment, or refusing to change a name for a while, an app's production that does not read
back for a while, resolvers that go on answering what they last read, the last server going quiet, coming back and retired while another takes the address over
and fails, and the edge's own pass giving the address back

## What was checked

**Yes**, every CI run that touches a spec: every state of `EdgeGivenBackMC` (35,460) and of `EdgeGivenBackUnpublishedMC`
(438: a control plane that publishes no names), with liveness. Six naive versions must break: one that gives the
address back two minutes after it was turned off whatever became of the names, one that waits for a names pass where
none runs, one that destroys the last server as soon as none holds the address, a names pass that records of the edge as
it finds it what it saw of the edge as it read it, one that records it though it held a name back, and one that records
it though a name there was refused

## What `EdgeGivenBack` claims

- `NobodySentToAStranger`: once the address was given back, for the provider to hand to another customer, no name Weft
  publishes is at it and no resolver remembers one that was. `EdgeGivenBackMC.must-fail-timer.cfg` gives it back two TTLs
  after edge mode was turned off, whatever became of the names.
- `NobodyCutOff`: the last server that carried the address is not destroyed while a name, published or remembered, leads
  a visitor to it. `EdgeGivenBackMC.must-fail-atonce.cfg` destroys it as soon as no server holds the address.
- `GivenBackInTheEnd`, `LastGoesInTheEnd`: an address turned off is given back, and the last server destroyed, so
  neither is billed for ever. `EdgeGivenBackUnpublishedMC.must-fail-waits.cfg` waits for a names pass on a control plane
  that runs none.

The two TTLs run from the first names pass that read the edge with no name belonging at its address, turned off or held
by no server, and that left none there. It records that only of the edge as it read it, and every change of the edge forgets
it: `EdgeGivenBackMC.must-fail-unfenced.cfg` records it of the edge it finds as it ends, which a server took meanwhile
and which was then turned off, with the names at its address. One pass runs at a time here: that another control plane's
older pass is put right by the next is `Names.tla`'s, within the first of the two TTLs.

A pass that finds a row that does not read back, one that a newer release wrote, say, leaves the names that hang on it
where they are and brings every other up to date (#1728). It then does not record that no name is at the address, as the
one it left may be: `EdgeGivenBackMC.must-fail-held.cfg` records it all the same. The same rule holds for the two other
records that a names pass leaves and that let something go: `names_moved`, after which a move's old server stops passing
the app's visitors on (`MovedCertificates.tla`), and `names_left`, after which a spread's server stops the app (decision
0178). Neither is written where a name of that app was held back.

A publisher may refuse to change one name, for a while, and take the others: its token has no right to one of the
domains, say. The pass finishes, and the refused name stays where it was. Where that is the address, the pass does not
record that the names have left: `EdgeGivenBackMC.must-fail-refused.cfg` records it all the same. A refused name that was
not at the address holds nothing up. Both claims of what happens in the end go by a publisher that takes the change in the
end (`Takes` is fair): while it does not, the address is kept, and billed.
