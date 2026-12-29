# 2005: A deploy is said to wait for a move only where a server would have the room after it

Date: 2026-12-29. Status: accepted. Adds to 0257 (choice 6) and 1846.

## Question

An app's next deploy needs more memory than its server has, and a move holds the app there: its own, which forwards for ten
minutes, or another app's at that server. Its deploy said "it moves once the move under way is over", also where no server had
the room. The person waited for what would not happen. What does it say, and is a server added for it meanwhile?

## Decision

**It says so only where some server would hold the app and take it with every move under way over.** Else it says at once why
none would, in the words it has with no move under way.

- **Room is judged as it will be then.** What a booked or staged move takes off a server is free there, and what it brings is
  held. What the app's own move holds counts as its own. Its own server counts too: another app may leave it the room.
- **An app on its way to a server that holds its whole figure still says that it moves there.**
- **Only the words change.** `MemoryMove::Stays` keeps the move as `why`, and has the reason for after it beside that
  (`once_over`). No move is booked earlier.
- **No server is added for an app, or kept, while a move holds it**, as before: `ShortOfMemory::new_server` and the loop's
  `still_short` go by `why`. A move that ends can free the room or be cancelled (1679), and a server costs money. A few minutes
  later the look asks again.

The rule is `ShortOfMemory::once_over` in `crates/domain/src/memory_moves.rs`. Once it is untrue,
`it_says_that_shop_moves_once_a_move_is_over_just_where_some_server_would_have_it_then` fails, in any world. Once a server is
added meanwhile, `a_new_server_does_not_help_an_app_that_a_move_holds_also_where_no_server_has_room` fails.

## Not chosen

- **Asking for room before asking for a move**, so that the reason itself becomes "no room": the autoscaler goes by the reason,
  and would add a server for an app that is on its way to another.
- **Judging by the room there is now**: a deploy whose own server is about to be freed would say that no server has the room.
