# `StepTold.tla`

## What it models

A step of something a store keeps, saved with the entry that tells its team of it (`TellsOfMoves` in
`crates/ports/src/tells_of_moves.rs`, a move's; `TellsOfSpreads` in `crates/ports/src/tells_of_spreads.rs`, the drop of
each spread on a failed server and a spread that begins or ends; both stores): control planes that each read where the thing stands and take a step
that is due there by compare-and-set, side by side, while writes fail and control planes stop between any two actions.
The table is a move's in small. A step brings no entry, one or two: a failover that also ends a move brings two. Leading a
move's visitors to its new server (`lead_telling`) is such a step too: from not led to led, once, with one entry where that
server lacks a certificate for a name and with none where it does not. The failover is `fail_over_telling`: an app
started on another server than its failed one, with its entry, and that of the move that had brought it there if the step
is what ended that move

## What was checked

**Yes**, every CI run that touches a spec: every state of `StepToldMC` (6,576 of them: two control planes, two faults),
deadlock checking on. Two naive versions must break: the step first and its entries after it, and the entries written
whether or not the step took

## What `StepTold` claims

- `NeverUntold`: no step is taken without all of its entries. Whoever looks right after it finds them.
- `NeverUntrue`: no entry tells of a step that was not taken.
- `NeverTwice`: no step is told twice.
- `DueIsTold`: where a step is due, the thing goes on from there in the end, and the step it went by is told whole.

The store judges the step against the thing as it holds it then, and writes the entries in the same step, all or none.
`StepToldMC.must-fail-split.cfg` takes the step first: a control plane that stops before the entry leaves a step nobody is
ever told of, since every later look finds the thing gone on already
(`leaves_the_move_as_it_was_when_the_word_cannot_be_written` in the store's contract).
`StepToldMC.must-fail-blind.cfg` writes the entries whether or not the step took: of a move switched by one control plane
and called off by another at once, the team reads both (`of_two_callers_at_once_one_alone_takes_the_step_and_tells` and
`a_step_that_is_not_taken_writes_nothing` there).

A server that starts or stops draining is such a step too (`TellsOfServers::stand_telling` in `crates/ports/src/tells.rs`),
with one entry. It may come back to where it stood, where a thing of this model does not: each time is then a step of
its own, judged against the standing the store holds, and told by its own entry. Whose drain it is by then is
`WhoDrains`'s. The same two versions are held off by `a_server_that_starts_or_stops_draining_has_its_entry_right_after_it`,
`a_server_stands_as_it_did_when_the_word_cannot_be_written`, `a_server_that_may_not_stand_so_tells_nobody` and
`of_two_callers_at_once_one_alone_has_the_server_drain_and_tells` in `weft_testkit::tells_of_servers_contract`.

A server given up on because its agent never called in is such a step too (`TellsOfServers::bury_telling` there), with one
entry: from no record to a retired one, which never comes back. It is judged against the record the store holds then, which
the agent's first call may have made. When it is due is `ServerLifecycle`'s. The same two versions are held off by
`a_server_given_up_on_has_its_entry_right_after_it`, `a_server_has_no_record_when_the_word_cannot_be_written`,
`a_server_that_has_a_record_is_not_given_up_on_and_tells_nobody` and
`of_two_callers_at_once_one_alone_gives_up_on_the_server_and_tells` in `weft_testkit::tells_of_servers_contract`.

An app that starts elsewhere takes a move along where one had switched it onto the failed server: two things of this
model that go by one step, each with its entry. A control plane that did not read that move has no word for it, so the
step is not taken, and is due still for the next pass, which reads it. A move that this release cannot read (a cause a
later one added, left behind when an operator went back) is one no pass ever reads: refused for it, the step would be due
for good, against `DueIsTold`. So the failover ends such a move of the app in the same step, in whichever phase in flight
it is, and the step is one with the app's entry alone. That the move ended is in its row, with why, and in no entry
(`an_app_with_a_switched_move_nobody_can_read_fails_over` and its like for the other phases, in
`crates/adapters/postgres/src/tests_failover.rs`). A spread of the app that this release cannot read, on the server the
app starts on, ends in that step too, with no entry. So do, in a step of their own under the same lock and only while the
server's agent is quiet (`MoveStore::end_unread`), the booked and staged moves that touch a failed server, the
switched and started ones that left it, whose app stays on the target, and the spreads on it, those of each that this
release cannot read: they are `Moves`'s `FailoverCancel` and `FailoverCancelSwitched` and `Spreads`'s `DropDead` for rows
with no word, and no step of this model, which is of steps that are told (`tests_failover_unread.rs` there). The same two
versions are held off by
`a_failover_that_ends_a_move_has_both_entries_right_after_it`,
`an_app_stays_when_a_word_of_its_failover_cannot_be_written`, `a_failover_that_is_not_taken_writes_nothing` and
`of_two_control_planes_failing_over_at_once_one_alone_tells` in `weft_testkit::tells_of_moves_contract`.
`ServerFailover` writes its log in the step of the failover already.

A move that is booked is such a step too (`TellsOfMoves::book_telling`), with one entry: from no move to a booked one, for
a drain's next app, one off a busy server, one that evens two servers out and one that a deploy waits for. The caller reads
all that the entry says before it books: the app's name, why, and the record that the owner of a custom domain has to change.
Each booking is a thing of its own, by its id, which never goes back to no move. What may be booked is judged with the pool
as the store holds it then, and is `Moves`'s, `WhoDrains`'s and `Autoscaler`'s. The same two versions are held off by
`a_booking_has_its_entry_right_after_it`,
`leaves_no_move_and_holds_no_room_when_a_bookings_word_cannot_be_written`, `a_booking_that_is_refused_writes_nothing` and
`of_two_bookings_of_one_app_at_once_one_alone_is_made_and_told` in `weft_testkit::tells_of_moves_contract`.

A move that ends, and one that has not started in time, go on by `advance_telling`. One that is called off
(`cancel_telling`) takes the server it was leaving along where its drain stops with it: two things of this model that go by
one step, told by one entry. The caller brings one entry for each way the step can come out, and the store writes the one
that holds, so none says that a server takes apps again which does not. Whose drain stops is `WhoDrains`'s. The same two
versions are held off by `a_cancel_has_its_entry_and_its_drained_server_back_right_after_it`,
`leaves_the_move_and_its_server_when_a_cancels_word_cannot_be_written`,
`a_cancel_that_is_not_taken_writes_nothing_and_frees_no_server` and `of_two_callers_at_once_one_alone_cancels_and_tells` in
`weft_testkit::tells_of_moves_contract`.

A failover drops all the spreads on a server in one step, each of them a thing of this model that goes with one entry. One
the control plane has no word for stays, due still, for the next pass to read and take. The same two versions are held
off by `each_spread_dropped_has_its_entry_right_after_it`, `every_spread_stays_when_the_word_of_one_cannot_be_written`,
`a_spread_with_no_word_stays_and_the_word_of_one_that_is_gone_is_not_written` and
`of_two_control_planes_dropping_at_once_one_alone_tells` in `weft_testkit::tells_of_spreads_contract`.

A spread that the autoscaler begins or ends is such a step too (`TellsOfSpreads::spread_telling` and `end_telling`), each
with one entry. One that was starting is gone at once and one that was serving leaves: the caller brings an entry for each,
and the store, which alone knows how far the spread is by then, writes the one that holds. An app may be spread to a server
it left, where a thing of this model does not come back: each spread is then a thing of its own, told by its own entries, and
an end decided on a read of an earlier one is true of the one it ends, as what it says depends only on where that stands now.
What may be spread is `Spreads`'s. The same two versions are held off by `a_spread_that_begins_has_its_entry_right_after_it`,
`a_spread_that_ends_has_the_entry_that_holds_right_after_it`,
`a_spread_does_not_begin_when_its_word_cannot_be_written`,
`a_spread_stays_as_it_was_when_the_word_of_its_end_cannot_be_written`, `a_spread_that_may_not_begin_writes_nothing`,
`a_spread_that_leaves_already_or_is_not_there_ends_with_no_entry` and
`of_two_control_planes_at_once_one_alone_begins_or_ends_a_spread_and_tells` in `weft_testkit::tells_of_spreads_contract`.

A custom domain that moves to the team that proved it its own (decision 0182) is one more such step
(`TellsOfDomains::move_to_telling` in `crates/ports/src/tells_of_domains.rs`), judged against the project that holds it
as it moves, with one entry for the team it leaves, or none where that project no longer exists. It may come back to a
project it left, where a thing of this model does not: each move is then a step of its own, told by its own entry, and
one made on a read from before such a round trip is due still and its entry right, as both depend only on the project
that holds the domain now. Who gets the domain is `DomainProof`'s. The same two versions are held off by
`a_domain_that_moves_has_its_entry_right_after_it`, `a_domain_stays_where_it_was_when_the_word_cannot_be_written`,
`a_domain_that_does_not_move_writes_nothing` and
`of_two_teams_at_once_one_alone_gets_the_domain_and_one_entry_is_written` in `weft_testkit::tells_of_domains_contract`.

A choice of who holds a team's edge address and who stands by, and edge mode turned off, are such steps too
(`TellsOfEdges` in `crates/ports/src/tells_of_edges.rs`), each with one entry and judged against the revision of the
edge that was read. An address may come back to a server it left, where a thing of this model does not: the revision
never does while the team keeps the edge, so each time is a step of its own, told by its own entry. Who holds the
address is `EdgeAddress`'s, and what a look goes by `EdgeLooks`'s. The same two versions are held off by
`a_choice_has_its_entry_right_after_it`, `an_end_has_its_entry_right_after_it`,
`a_choice_that_is_refused_writes_nothing`, `an_end_that_is_refused_writes_nothing`,
`of_two_callers_at_once_one_alone_changes_the_edge_and_tells` and
`leaves_the_edge_as_it_was_when_the_word_cannot_be_written` in `weft_testkit::tells_of_edges_contract`.

That a team is told its edge's address is kept, as a name still leads there after edge mode was turned off, is such a step
too (`TellsOfEdges::edge_kept_telling` there): from not told to told, once, with one entry. The mark is the place, and it is
judged with the edge as the store holds it then: at the address and the revision that were read, turned off, its names not
left. An edge turned off changes no more, and its mark goes with it as it is forgotten, so one turned on anew is another
thing. Until when the address is kept is `EdgeGivenBack`'s. The same two versions are held off by
`an_address_kept_has_its_entry_right_after_it_and_once`, `an_address_that_is_not_kept_tells_nobody`,
`of_two_callers_at_once_one_alone_tells_that_an_address_is_kept`,
`an_address_is_not_marked_when_the_word_cannot_be_written` and `an_edge_turned_on_anew_can_be_told_of_again` in
`weft_testkit::tells_of_edges_contract`.

A server in a team's cloud account that is recorded, freed or forgotten is such a step too (`TellsOfClouds` in
`crates/ports/src/tells_of_clouds.rs`), each with one entry and judged against the row the store holds: `created_telling`
goes from a row with no machine to its machine, `freed_telling` from a row with no machine to none, and `forget_telling`
from any row to none. None makes a row, so none comes back. Which entry a server gets and when is `ServerTold`'s, whose
"changed something" these are. The same two versions are held off by `a_server_made_has_its_entry_right_after_it`,
`a_server_freed_or_forgotten_has_its_entry_right_after_it`,
`a_server_stays_as_it_was_when_the_word_cannot_be_written`, `a_place_stays_kept_when_the_word_cannot_be_written`,
`a_server_with_no_place_or_a_machine_is_not_made_again`, `a_server_that_may_not_be_freed_tells_nobody`,
`a_server_that_is_not_forgotten_tells_nobody`,
`of_two_callers_at_once_one_alone_changes_the_server_and_tells` and
`of_one_that_records_and_one_that_frees_at_once_one_alone_tells` in `weft_testkit::tells_of_clouds_contract`.

A team's plan that starts, lapses or has a payment declined is such a step too (`TellsOfBilling::save_billing_telling` in
`crates/ports/src/tells_of_billing.rs`), with one entry. It is judged by its caller, who reads where the plan stands and
saves it under the team's billing lock: the lock is what makes the read and the step one here, and the store refuses
another team's. A plan may lapse and start again, where a thing of this model does not come back: each time is then a
step of its own, told by its own entry. What the standing becomes is `PlanStanding`'s. A step whose entry cannot be
written is due still when Stripe's event is handled again. The same two versions are held off by
`a_plan_that_moves_has_its_entry_right_after_it`, `a_plan_stays_as_it_was_when_the_word_cannot_be_written` and
`a_plan_saved_under_another_teams_lock_is_refused_and_tells_nobody` in `weft_testkit::tells_of_billing_contract`.

What it does not claim: when a step is due and what its entry says, which are its caller's, and what a move's steps are,
which is `Moves`'s, or a spread's, which is `Spreads`'s. A thing never comes back to a place it left, as a move does not;
a server that goes offline again is `ServerOffline`'s. An entry no store can ever write is not modelled: it would hold its
step up for ever, so the stores write an entry's text without the one character that Postgres refuses, NUL.
