# 1679: No server is added for a deploy once a move of its app was cancelled

Date: 2026-12-28. Status: accepted. Adds to 0257 (choice 6).

## Question

An app whose larger figure does not fit moves to a server with room, and one that cancelled the move is not tried again for
that deploy (0257). With no other left the deploy waits, and a server that Weft adds could take the app. Is one added after a
move of it was cancelled?

## Decision

**No, whichever server cancelled it.** Once a move of an app for memory was cancelled since its waiting deploy was made, a new
server counts as no help to that deploy, also when the server that cancelled is gone.

- **A server the team already has, and that would do, still takes the app.** Only adding one stops
  (`takes_no_server_that_cancelled_a_move_for_this_deploy`).
- **Deploying the app again tries once more**, as the waiting deploy says: only moves cancelled since the newest deploy was
  made count (`an_app_is_handed_on_with_the_moves_cancelled_since_its_newest_deploy_was_made`).

**Why**: what stopped the move may be the app's own, and then it fails on every server. Each new one would be made, fail and be
destroyed, and the next look would find no server with room and add another. The team pays for each.

What it costs: where only that one server was at fault, a new one would have helped, and the deploy waits until somebody
deploys again.

The rule is `ShortOfMemory::new_server` in `crates/domain/src/memory_moves.rs`. Once it is untrue,
`a_new_server_does_not_help_an_app_whose_move_was_cancelled_for_this_deploy` fails. The autoscaler goes by it from #1680 on.

## Not chosen

- **Passing by only the server that cancelled**, as for the servers a team has: those run out, and new ones do not. Each has
  an id that has cancelled nothing yet, so nothing would end it.
- **Adding one after some reasons and not others**: a move keeps its reason as words for people, which do not say
  whether the app or the server was at fault.
- **Adding a set number of servers for a deploy, then none**: one more figure to keep and explain, for what one more deploy
  does, when a person chooses it.
