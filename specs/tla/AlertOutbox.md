# `AlertOutbox.tla`

## What it models

One alert mailed to a team's confirmed addresses (decision 0100; `crates/ports/src/alerts.rs`, both stores,
`crates/application/src/alerts.rs`): control planes claiming it under a lease, mailing the addresses not yet mailed one
at a time, each only while their own lease has time left, telling the store after each, a relay refusing a mail, control
planes crashing, or stalling past their lease with a mail sent and not yet told, letting go of a claim whose lease ran
out, and the alert given up after its last claim

## What was checked

**Yes**, every CI run that touches a spec: every state of `AlertOutboxMC` (3,938 of them: two control planes, two
addresses, three claims, one crash or stall), with every alert ending. Two naive versions must break: mailing every
address on each claim, and sending after its own lease ran out

## What `AlertOutbox` claims

- `MailedOnce`: no address is mailed an alert twice, unless a control plane crashed or stalled past its lease with a
  mail sent and not yet told to the store: once more for each such crash or stall, never more.
- `SentMeansMailed`: an alert ends as sent only once every address was mailed it.
- `ClaimsWithinLimit` and `EveryAlertEnds`: an alert is claimed no more often than it may be, and every alert ends,
  sent or given up; `EndedStays`: once ended, it stays as it ended.

The store takes a claim's word that it mailed an address, and how it ended, only while it still holds that claim (its
count of claims, `tries`), and a claim mails only the addresses the store does not already hold as mailed. A control
plane sends only while its own lease has time left as it reads its clock, and lets go of a claim whose lease has run
out. `AlertOutboxMC.must-fail-resend.cfg` mails every confirmed address on each claim: an address mailed by a claim
whose lease ran out is mailed again by the next. `AlertOutboxMC.must-fail-overrun.cfg` sends after its own lease ran
out: another control plane has claimed the alert meanwhile, and both mail the same address. Writing the model found
that a control plane must let go of a claim it holds past its lease: two that each sat on one deadlocked the outbox.
