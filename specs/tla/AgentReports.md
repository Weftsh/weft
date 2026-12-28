# `AgentReports.tla`

## What it models

What an agent says of its apps beside its claims (issue #1842, decision 0043; `bins/agent/src/sending.rs`): their
minutes, what they wrote to disk and what they are doing. One kind of the three, as each has a mark, a sender and a call
of its own: the claim loop and the thread beside a job both asking for a report, what there is to say moving on
meanwhile, a control plane that takes a call, fails it, takes it with its answer lost or never answers, and an agent told
to stop while it still has a job

## What was checked

**Yes**, every CI run that touches a spec: every state of `AgentReportsMC` (3,827 of them: three changes of what there is
to say, two calls that fail). Six other ways must break: whoever asks waiting for the answer, a thread for each ask, an
ask dropped while one is under way, the mark taken away after the word is read, what was sent counting as taken, and a
sender that ends as the agent is told to stop

## What `AgentReports` claims

- `AskingWaitsForNoAnswer`: whoever is to ask can at once, whatever is under way.
- `NeverAnOlderWord`: the control plane never has an older word in place of a newer one.
- `SentInTheEnd`: what there was to say at the last ask, or something newer, is sent in the end, with no ask after it.
- `TakenInTheEnd`: what was not taken is sent again. Once calls fail no more, the next ask has it taken.
- `LeavesInTheEnd`: an agent told to stop has nothing under way once its loop has ended, and stops.

`AgentReportsMC.must-fail-waits.cfg` is the agent as it was: its next claim began 1.0 to 1.6 seconds after a deploy's end,
70 ms from the database. `AgentReportsMC.must-fail-each.cfg` starts a thread for each ask, and a call that is slow has its
older word taken last. `AgentReportsMC.must-fail-drops.cfg` lets go of an ask made meanwhile, and
`AgentReportsMC.must-fail-late.cfg` of one made as the sender reads: what the last deploy did is not said until something
else asks. `AgentReportsMC.must-fail-forgets.cfg` never makes up for a call that failed, and
`AgentReportsMC.must-fail-leaves.cfg` says nothing of what its last job did.

Taken as given: a call the agent gave up on, whose connection it closed, is not taken after a later one. A word is a
number that only grows, so one that comes back to what it was is not modelled: where the newer one's answer was lost,
the agent takes the older for said, and all of it goes again within a minute (states) or five (disk). Not modelled
either: an agent that is killed, whose next one knows of nothing that was taken and says all of it.
