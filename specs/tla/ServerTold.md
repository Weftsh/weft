# `ServerTold.tla`

## What it models

When a team is told in `weft activity` of a cloud server that was added, found, freed or destroyed (`create_server`,
`settle` and `destroy_server` in `crates/application/src/clouds.rs`; the phases are `ServerLifecycle`'s). Two control
planes look after one server side by side: its place is reserved, the provider is asked to make it (it does, refuses, or
its answer is lost with the machine made or not), and the store records it. A reservation with no answer is settled in two
steps, the provider's list and then the store's. A retired server is destroyed at the provider (it does, refuses, or has
it no more), and the store forgets it. The provider and the store are never written in one step: between any two of these
a write fails, a control plane stops, the account's owner deletes the machine, or a person removes the server by hand

## What was checked

**Yes**, every CI run that touches a spec: every state of `ServerToldMC` (3,586 of them: two control planes and a person's
removal at one server, two faults), deadlock checking on. Two naive versions must break: the store's step first and its
entry after it, and the entry written whether or not that step changed anything

## What `ServerTold` claims

The rule: the store's step after the provider's answer brings its entry with it, both or neither, and only if that step
changed something. Recording a server brings "added" after the provider's own answer and "found" after a list; taking its
row away brings "freed" for a reservation and "destroyed" for a server.

- `NeverUntold`: no server is recorded by Weft's own look without its "added" or "found", and none is forgotten by one
  without its "destroyed" or "freed". Whoever looks right after the step finds the entry.
- `NeverUntrue`: no entry says "added" or "found" of a machine that was never made, "destroyed" of one that is not gone, or
  "freed" of one that runs or was recorded. So a machine the provider refused to make is never told of as added or found,
  and one it refused to destroy never as destroyed. A refused create whose release could not be written is rightly "freed"
  later.
- `NeverTwice`: a server is told of once as it comes, "added" or "found", and once as it goes, "freed" or "destroyed".
- `MadeIsTold`: a machine that was made is told of in the end, or a person asked to remove it, or its owner deleted it
  before Weft knew of it.
- `GoneIsTold`: a retired server that is gone from the provider is told of in the end as destroyed, or as freed where its
  row never had its machine, or a person asked to remove it.
- `HistoriesKept`: what recorded the server and who forgot it are written down apart from the log, for the claims to read.

`ServerToldMC.must-fail-split.cfg` takes the store's step first, as the code did when this was written: a control plane that
stops before the entry leaves a server that is recorded, or gone, and every later look finds nothing left to do.
`ServerToldMC.must-fail-blind.cfg` writes the entry whether or not the step changed anything: two control planes that both
saw the machine in the list both tell that it was found.

What "changed something" has to mean, for the store:

- Recording takes only a row that is there and has no machine. A row that is gone stays gone: one put back by a late list
  is a destroyed server that is told of again. `CloudStore::created` is an upsert, so the step that tells is stricter.
- Freeing takes only a row that has no machine. One control plane may see the machine in its list, the owner delete it, and
  another not see it: once the first has recorded the server, the second's "freed" is of a server the team was told was
  found. `CloudStore::forget` takes a row either way, so the step that tells is stricter here too.
- Forgetting a destroyed server takes only a row that is there.

What is taken as given: a reservation is settled only once no answer can still be on its way (`RESERVATION_SETTLES`), as in
`ServerLifecycle`; a machine that runs is in the provider's list (`settle` asks twice before it frees); and an id is
reserved once, as each is new.

What is not claimed: that a team is told of what a person did. A removal by hand writes no entry of its own in the activity
log, also where it settles the reservation first, and neither does a server a person creates, which is not modelled. A
person's removal that stops half way is finished by Weft's own look, which then tells of its own step. Nor is it claimed
that a server is retired only when it may be, or a reservation kept while its agent has called in (`ServerLifecycle`), and
a server that is given up on is a step of the store's alone (`StepTold`).

A server destroyed is held to this in `crates/application/src/autoscaling_told_tests.rs`: forgotten with its entry
(`Autoscaling::destroy_telling` in `clouds_told.rs` there) by the look that retires it and by the upkeep of a later one.
`split` is held off by `a_server_the_autoscaler_destroyed_is_kept_until_the_log_can_say_so`,
`a_retired_server_the_upkeep_destroyed_is_kept_until_the_log_can_say_so` and
`a_server_destroyed_by_a_control_plane_that_stopped_is_told_of_by_the_next_look`, and `blind` by
`of_two_control_planes_that_finish_a_retired_server_one_tells_and_the_other_weighs_the_pool_later`.

A server found or freed after a lost answer is held to it in the same file: the upkeep records it with `created_telling`
and frees its place with `freed_telling`, each with an entry of its own (`Autoscaling::settle_telling`). `split` is held
off by `a_server_found_after_a_lost_answer_stays_a_reservation_until_the_log_can_say_so`,
`the_place_of_a_server_never_made_is_kept_until_the_log_can_say_it_is_free` and
`two_servers_settled_in_one_look_have_an_entry_each_and_one_unwritten_hides_no_other`; `blind` by
`of_two_control_planes_that_settle_a_reservation_one_tells_and_the_other_weighs_the_pool_later`; and what freeing has to
mean by `a_server_recorded_between_a_looks_list_and_its_freeing_is_kept_and_never_called_freed`.

A server that is added is held to it there too: the autoscaler has the provider make the machine (`Clouds::make`) and
records it with `created_telling` (`Autoscaling::added_telling`). `split` is held off by
`a_server_the_autoscaler_added_stays_a_reservation_until_the_log_can_say_so`, `blind` by
`a_server_found_before_the_look_that_added_it_records_it_is_told_of_once`, and "added" of one that was never made by
`a_server_that_was_not_made_or_may_not_have_been_is_never_told_of_as_added`.
