# `EdgeAsked.tla`

## What it models

The address a provider makes for a team's edge, from the moment it is asked for (decision 0086): the answer lost, the
address made after the call was given up, a refusal to route it or to take it back, a store whose answer was lost and a
control plane that stops at any step, beside the edge's own pass, another account being connected in this one's place,
with what stands here left behind or with nothing said to be, and this one being connected again.
The pass and the leaving are taken step by step, what is kept, what the provider is asked and what the team is told each
on its own, and any of them may fail or be the last before a stop

## What was checked

**Yes**, every CI run that touches a spec: every state of `EdgeAskedMC` (1,433: three things going wrong), with liveness.
Twelve naive versions must break: one that keeps nothing before it asks, one that takes a lost answer for no address, one
whose pass does not wait for edge mode to be turned on, one whose pass does not read the edge, one that leaves the
account without reading it, one that does not keep that it gives an address back, one that does not keep that the account
was left, one that keeps it only afterwards, one that takes what it kept as proof that the account was left, one that
connects the same account again without writing back what it read, one whose mark does not say when it was made, and one
that takes an address the account connected since does not show for one never made

## What `EdgeAsked` claims

- `NoneLeftBilled`: every address the provider made is in the end held by an edge, given back, or one the team was told
  of as its account was left, whatever went wrong. `EdgeAskedMC.must-fail-unrecorded.cfg` keeps nothing before it asks,
  and `EdgeAskedMC.must-fail-hasty.cfg` takes a lost answer for an address never made while the call may still make it.

  An account connected with nothing said to be left behind is checked against the ids of what Weft made, and an address
  whose answer was lost has none: the connect goes through, and may be of another account. A look that finds no such
  address there proves nothing, so the team is told that it may be in another account (`wondered`), also of one never
  made. `EdgeAskedMC.must-fail-elsewhere.cfg` forgets it (#1703).
- `HeldByItsEdge`: the address of an edge that is on is never given back. `EdgeAskedMC.must-fail-unlocked.cfg` looks while
  edge mode is being turned on, and `EdgeAskedMC.must-fail-blind.cfg` gives back what was asked for without reading
  whether an edge was recorded with it, as `EdgeAskedMC.must-fail-leaving.cfg` does when another account is connected in
  this one's place.
- `GivenBackIsTold`: an address the provider took back from a look is told in the end. What the look is about to do is kept
  before the provider is asked. `EdgeAskedMC.must-fail-untold.cfg` keeps nothing of it, so the entry that could not be
  written is lost: the next look finds no address and has nothing to say.
- `AnsweredIsSaid`: where the provider answered and only the entry could not be written, it is told as given back, not as
  one that may still be there.
- `SaidOnlyOfOneGone`: Weft never says that it gave back an address the provider still holds. To another account's token
  the address is not there, so that the account is left is kept, and before it is.
  `EdgeAskedMC.must-fail-another.cfg` does not keep it, and `EdgeAskedMC.must-fail-late.cfg` does only afterwards: a stop
  in between, and the next look asks the wrong account.
- `ToldOnlyOfOneLeft`: the team is told that the address may still be there, and that Weft holds its account's token no
  more, only once that account is gone. The mark is written before the account is left, so a leaving that stops in
  between leaves the mark and the account both: the pass and the last look then go on as if Weft had been about to give
  the address back. `EdgeAskedMC.must-fail-trusting.cfg` takes the mark at its word.

  Which account is connected is known by when it was: one connected before the mark was made is the one the address was
  asked of. Connecting the same account again (a new token, a new limit) makes that time anew, so what was read of an
  address is written back first: `EdgeAskedMC.must-fail-unwritten.cfg` does not. And the mark is kept with its own time,
  not the time the address was asked for: `EdgeAskedMC.must-fail-undated.cfg` connects the account again and then has a
  leaving cut off. An address whose answer was lost is written back too: nothing shows whether the new token is its
  account's, so a look goes on, gives it back where it finds it, and says otherwise that it may be in another account,
  never that Weft holds the account's token no more.

One address is asked for: a second attempt asks for one of its own, by another name. A provider that takes no address
back for ever, or whose token ran out, is not in the model: the team is told instead. An address that whoever asked for
the edge was answered about, as it was refused, has no entry and no claim here. Where the clean-up cannot keep that it
gives the address back it does so all the same, and whoever asked is told; the model keeps it always. An entry told
twice, because what was asked could not be forgotten after it, is not counted.
