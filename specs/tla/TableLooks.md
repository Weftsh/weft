# `TableLooks.tla`

## What it models

What a router's look at its routing table sees while another caller reads a change to it, and whom that turns away
(`Watched` in `bins/router/src/watched.rs`; decisions 0056, 0086, 0167 and 0176), which the other models of the router
read in one step: the agent writing one table after another, each listing who asks or not, or without the project they
ask for; a connection an edge server passes on, whose PROXY header, signed or not, comes in two steps, its first byte
and then the whole of it, and whose sender each table lists with a key, with none or not at all; a call another server's
router brings, an app's call, a connection for a host passed on, one of an address over its share, a request with an
`X-Forwarded-For`, an authority's challenge, a request a project's gate or firewall judges, or one for a route the table
has, looked up step by step beside another caller who takes the lock, reads and keeps a table

## What was checked

**Yes**, every CI run that touches a spec: every state of `TableLooksMC` (492,043 of them, one look of each kind).
Sixteen naive versions must break: deciding each of twelve looks by one that waits for nobody, waiting in the look every
request takes, letting in whoever comes while a change is read, letting in whoever a change that takes their project
away has no rule for, and taking whether a header's sender is listed from one table and its key from another

## What `TableLooks` claims

- `ListedNeverClosed`: nobody is turned away whom every table lists from the moment they came (for a header with no
  signature: lists with no key, the table kept as it came too). Twelve looks turned such callers away: while another
  caller read the table that added them, the look made do with the one before. There is a config for each,
  `TableLooksMC.must-fail-once-<look>.cfg`, which is what the router did:
  - `header`: a connection an edge server passed on was closed (#1299).
  - `crossed`: a call another server's router brought was refused, as from a server that does not run the calling app.
  - `call`: a call from an app, or to an app, that the change adds was refused.
  - `host`: a TLS connection for a host the change begins to pass on was taken for one of this server's own.
  - `share`: a connection from a server the change adds was closed, as from a visitor who holds too many.
  - `forwarded`: the `X-Forwarded-For` of a forwarder the change adds was not believed.
  - `challenge`: an authority's challenge for a host the change begins to pass on was answered 404.
  - `person`: somebody the change adds to a project's access, or to its team, was refused.
  - `token`: a bypass token the change adds was refused.
  - `link`: a grant or a share link under a signing key the change adds was refused.
  - `session`: a session was not taken, as the table before names no sign-in.
  - `address`: an address the change lets in was refused by the project's firewall.

  So whoever the first look does not find is looked for again, waiting for that change, before they are turned away. The
  look for whom an `X-Forwarded-For` is believed from is one look that waits. So is the one for whether an app's project
  is linked to the service it connects to (decision 2051, `services.rs`), and, where another server's router brought the
  connection, may call it from there, which is no kind of its own here. And so is the one for a service at a host no route
  has, and for the password it opens with (`service_hosts.rs`).
- `StrangersClosed`: nobody is let in whom neither the table the router had as they came nor any newer one lists.
  `TableLooksMC.must-fail-trusts.cfg` lets in whoever comes while a change is read. A change may also take the project
  away, with its policy and its firewall: `TableLooksMC.must-fail-gone.cfg` takes that for a project that keeps nobody
  out. So a project is judged only by a table that has it at the host.
- `UnsignedOnlyWithoutAKey`: a header with no signature is let in only by a table that lists its sender with no key, one
  in place once the whole header was there or after. `TableLooksMC.must-fail-apart.cfg` takes whether the sender is
  listed from the table at the first byte, and asks the one after the whole header only for its key: a table that lists
  it no more names none. So the look after the whole header answers both (`Sender` in `peers.rs`), waiting for a change
  being read unless the sender is listed with a key, and `StrangersClosed` holds of a header from then on.
- `RequestsNeverWait`: a request for a route the table has, with no `X-Forwarded-For`, waits for no change being read.
  `TableLooksMC.must-fail-waits.cfg` has the look itself wait, whoever asks.
- `WaitsOnlyForAChange`: nothing waits where the table has not changed.
- `Decided`: whatever comes is let in, closed or answered.

The router is held to it by tests in `bins/router/src`: in `edge_looks_tests.rs`
`answers_what_an_edge_server_passes_on_while_another_caller_reads_the_table_that_adds_it`,
`turns_a_stranger_away_without_a_wait_where_the_table_has_not_changed`,
`a_visitors_request_for_an_app_here_waits_for_no_change_being_read`,
`passes_on_a_connection_for_a_host_while_another_caller_reads_the_table_that_passes_it_on` and
`asks_the_server_a_change_another_caller_is_reading_passes_a_host_on_to_for_a_challenge`; in `edge_signed_tests.rs`
`judges_a_header_by_the_one_table_there_is_once_the_whole_of_it_came`; both tests of `calls_looks_tests.rs`; those of
`serve_looks_tests.rs`, for a project's gate; in `serve_firewall_tests.rs`
`lets_in_an_address_that_a_change_another_caller_is_reading_lets_in` and
`an_address_neither_table_lets_in_is_refused_and_one_the_table_before_lets_in_waits_for_no_change`;
`a_server_a_change_another_caller_is_reading_adds_is_never_closed` in `connections_tests.rs`; and
`believes_who_a_forwarder_a_change_another_is_reading_adds_says_its_visitor_is` and
`checks_under_every_key_a_changing_control_plane_names_and_its_one_key_otherwise` in `state_tests.rs`; and
`a_link_that_a_change_another_caller_is_reading_adds_is_waited_for_and_one_it_takes_away_is_gone` and
`an_app_that_neither_the_table_nor_the_change_being_read_links_is_closed` in `services_tests.rs`; and
`a_server_that_a_change_another_caller_is_reading_adds_is_waited_for_and_one_it_takes_away_is_gone` in
`services_across_tests.rs`; and
`a_service_a_change_another_caller_is_reading_adds_is_waited_for_and_its_old_password_opens_nothing` in
`service_hosts_tests.rs`. Not modelled: a table that cannot be read or parsed, which leaves the one before it
standing; how a header's signature is checked (`signed_pass.rs`), and a listed key that another takes the place of, or
that is taken away: a header is judged by the key of the table before until the change is read; and a host whose route
the change takes away as it begins to pass the host on, which is answered by the route until the change is read.
