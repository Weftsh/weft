# 0038: A server's whole life, modelled

Date: 2026-12-02. Status: accepted.

## Question

The maintainer asked for server scaling and infrastructure to be treated as state machines, with TLA+ across
the key workflows. The autoscaler's model (`Autoscaler.tla`) treats making a server as one step that always
works. In the code it is four steps against two systems that can each fail on their own: a reservation under the
account's limit, the provider's create call, recording the machine's id, and the machine's agent calling in. What
happens between those steps?

## What the model found

`specs/tla/ServerLifecycle.tla` models every step, with the provider's answer lost (a timeout after it acted, or
before), a control plane crashing between any two steps, a first boot that never calls in, and two control
planes at once. Against the code as it was, it found three faults:

- **A dead server held the autoscaler for ever.** While any server Weft made had not called in, the policy held
  ("a server is booting"), and nothing ever gave up on one whose first boot failed. One bad boot stopped all
  scaling, and the customer paid for the dead machine indefinitely (`must-fail-nodeadline`).
- **A lost answer could pass the customer's limit.** On any error from the provider, the reservation was freed.
  An answer lost after the provider had made the machine left a machine that counted for nothing, and the next
  create made a second one over the limit (`must-fail-forget`).
- **A crash between making the machine and recording it left a machine nobody managed**, billed and never
  destroyed (`must-fail-noreconcile`).

## Decision

- **A server has phases, and a table says how it moves between them.** `crates/domain/src/server_phase.rs`
  holds them as data: reserved, booting, active, draining, retired, gone. Its transition table equals the model's
  `Transitions`, and a conformance test fails if they differ. The model also checks that every step it takes
  between phases is in that table.
- **Only a definite refusal frees a reservation.** When the provider's answer is lost, the reservation keeps its
  place under the limit, and the person creating the server is told so.
- **Every autoscaler pass settles reservations it has waited 10 minutes on**, by listing the provider's machines
  by tag and name. A machine that is there becomes the server it is. A reservation with no machine is freed. A
  tagged machine with no reservation is left alone: another Weft may share the account, and its servers are not
  ours to remove. Changed 21 December 2026: the list is every page of it, or the pass is an error. Hetzner answers
  fifty servers at most at a time, and a machine on a later page was freed as never made, then billed for nobody. A
  reservation is freed only when two lists in a row lack its machine (one read as another machine is removed can miss
  a machine between two pages), and never while its agent calls in.
- **A server whose agent has not called in 15 minutes after creation is given up on** with a tombstone
  (`ServerStore::bury`): a retired record, written only if no record exists. An agent that calls in first keeps
  its server. One that calls in after finds itself retired, and nothing is placed on it. The next pass destroys
  it, through the same path as any retired server. Destroying without the tombstone could remove a server that
  had just called in and taken an app (`must-fail-unfenced`). Changed 21 December 2026: only where the account's
  scaling is `on` (`must-fail-anymode` does it in a dry run). Elsewhere the log and a mail say that it is billed and
  how to remove it, and it no longer counts as booting, so it holds up nothing else a dry run would say. Changed 22
  December 2026: the tombstone and the entry that says why are one step of the store's, both or neither (decision 0071).
- **Every pass tends every account the team connected**, whatever its mode (changed 21 December 2026): lost answers
  settled, retired servers destroyed. It looked only at the account it adds servers in, so a machine in a second
  account, or in one whose scaling is off, could be billed for ever (`ServerLifecycleAccountsMC`,
  `must-fail-oneaccount`). What one provider refuses keeps nothing else waiting.

Changed 21 December 2026: a person's removal (`weft servers destroy`) skipped both of these. It destroyed a server that
had not called in with no tombstone, so an agent calling in at that moment could be given an app on a machine about to
go; and it asked the provider to delete a reservation's machine by an empty id, took "not found" for gone, and forgot a
machine that went on being billed. Removal now follows the same life (`RemoveByHand` in the model, with
`must-fail-byhand-loses` and `must-fail-byhand-forgets`): a server that never called in is buried first, and one whose
provider never answered is settled first, so its removal is refused for the ten minutes an answer may still be on its
way. A machine's id is a type that cannot be empty (`MachineId`), so no call to a provider can name nothing. Lost
answers are now settled in every account, not only the one the autoscaler scales: with scaling off, a machine a person
had asked for was never looked for. A reservation in no list whose agent has called in is kept, by a pass or a person,
until it is retired, and freed then once its agent is quiet: an app may be placed on it, so a person's removal drains
and retires it first, as it does any server, and is refused while an app is there (`NoneForgottenInUse`,
`EveryPlaceGivenBack`, with `must-fail-quiet` and `must-fail-kept`). And Hetzner's listing is read page by page: its
fifty a page left servers out.

## Why

- These are the failures a customer pays for with no warning: machines they did not ask for, or a pool that
  silently stops scaling.
- The limits are generous on purpose. A create call takes seconds, and a first boot takes a few minutes.
- Leaving unknown tagged machines alone costs at worst an orphan the customer can see in their cloud console.
  Destroying another installation's server is not recoverable.

## What this leaves for later

- Telling the person, not only the activity log, when a server is given up on (the PRD's alerts).
- Tags that name the installation, so its own orphans can be removed safely.
