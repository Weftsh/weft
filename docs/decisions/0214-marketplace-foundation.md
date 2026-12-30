# 0214: Marketplace foundation and Self-Hosted Neon

Date: 2026-12-21. Status: accepted.

Decision 2051 adds who runs a service, how an app reaches it, that it stays on its server, and what becomes of its data.

## Question

How does Weft offer curated self-hosted services (databases, auth, caches, …) on a team's own servers, with
automatic env wiring into projects and BYO-S3 backup/restore for stateful ones, without turning Weft into a
managed SaaS for those services?

## Decision

- **A declarative catalog** in the domain (`weft_domain::marketplace`) lists every curated template: metadata,
  category, container/runtime spec, health check, required config, exported env vars, backup capability flags,
  and `available` vs `coming_soon`. Follow-on PRs add templates as catalog entries; they do not change the
  marketplace contract.
- **Instances are team-owned**, named like networks, capped at 50 per team. Provisioning creates a sealed
  password, places the service (agent starts the image), and tracks status (`provisioning` → `running`, plus
  `backing_up` / `restoring` / `failed` / `stopped`).
- **Linking a project** injects the template's exported env vars (for Self-Hosted Neon: `DATABASE_URL`) as
  project variables, so apps never copy secrets by hand (changed below: where, and in place of what).
- **BYO-S3 backup & one-click restore** is a first-class contract for stateful templates: the team configures
  its own S3-compatible bucket credentials (sealed at rest, never logged), triggers on-demand (and optionally
  scheduled) backups, and restores from a completed backup object in that bucket.
- **Self-Hosted Neon** is the first curated database template (Postgres 16, full backup contract, recommended):
  **Phase 1** (this decision) ships it as **Coming Soon** with the marketplace catalog, Postgres schema,
  API/CLI/MCP/SDK/dashboard, and BYO-S3 backup **config** contracts. **Phase 2** wires agent container
  reconciliation and live BYO-S3 `pg_dump`/`pg_restore`, then flips Neon to Available. Other roadmap slots
  (Coming Soon) cover Logto/Authentik, Valkey, Garage/SeaweedFS, Lago, **Svix** (recommended for webhooks),
  Umami/Plausible CE, GlitchTip/Uptime Kuma, Meilisearch/Typesense, n8n/Inngest/Trigger.dev,
  Soketi/Listmonk/Gotenberg, and self-hosted GitHub Actions runners.
- **Surfaces**: `marketplace.*` operations on the API, CLI, and MCP; a Marketplace page in the dashboard.
- Weft remains **open-code / source-available (`FSL-1.1-ALv2`)**.

## Consequences

- Migration `0089_marketplace` holds instances, links, backup config, and backup records.
- Agents reconcile Available templates (start/stop image, run backup/restore) once Phase 2 lands. Coming Soon
  entries are browseable only until their follow-on PR lands runtime support; Neon stays Coming Soon here so
  the foundation never ships a half-wired Available feature.

## Changed 21 December 2026: what a link writes, and what it leaves alone

A review of the foundation, before anything can be provisioned, found that a link wrote over a variable of the same
name without a word, that an unlink or a delete took `DATABASE_URL` away whoever had set it since, that both
environments were the default, and that nothing the project runs took the change.

- **A link never takes a variable's place.** It is refused, with what to do instead, where the project already has the
  name in an environment it would write: set by hand, or by another service's link. A project variable keeps the
  service that wrote it (`env_vars.service`), and an unlink or a delete takes away exactly those; a
  value set by hand since is the team's own and stays.
- **Production alone, unless someone says otherwise.** Any branch gets a preview, and a preview given the service
  reads and writes the very database production does, as the same user. `--environment both` says it is meant.
- **The links, the variables and the service change together**, in one transaction that holds the project against its
  deletion. Letting go of a service never opens its password: one that no longer opens could not be unlinked, and its
  delete left the variables for good.
- **A delete takes one last backup first**, and does all of this once that is complete (decision 2165).
- **What runs takes the change**, as with any variable (decision 0109): link, unlink and delete deploy again the
  environments they changed, say which, and take `--dry-run` and `--no-redeploy`. A link is `PUT .../links/{project}`,
  so the activity log names the project.
- They are project variables like any other, not write-only ones: `env pull` and `env export` give them out to whoever
  may read production's.

## Changed 21 December 2026: one backup or restore at a time, and backups that outlive the service

The same review found that a backup could begin while a restore was half done and be kept as a good one, that a late
report could say `running` over a restore, that a server gone quiet left its service `backing_up` for good, that the
records grew without end, and that deleting a service deleted the only way to its backups.

- **Every step a service takes is in one table** (`weft_domain::marketplace::TRANSITIONS`), equal to
  `specs/tla/ServiceOps.tla`'s by a test. One backup or restore is in hand at a time, begun under the service's row in the
  transaction that writes the backup's record. It has an id its server answers with, and an end, six hours on: past it a
  backup has failed and the service is as it was, and a restore has left the service failed. A word on any other work
  is late and changes nothing. A service whose restore did not end is only restored again, never backed up.
- **A backup's record says what it is of** (the service's name, its template, its bucket) and what it holds (its size and
  its SHA-256: there is no complete backup without them). It outlives the service: a service of the same template,
  whose backups go to the same bucket, lists it and can be restored from it. A service keeps the records of its newest 50
  dumps and its newest 10 failures, apart, so that failing never pushes out a dump; a team keeps 200 dumps of services it
  deleted. The objects stay in the team's bucket, which is theirs to clean.
- **What this asks of the runtime**: a server stops a backup or a restore by the end it was told. The model's
  `Outlives` shows what happens otherwise: the next one runs beside it.

## Changed 21 December 2026: nothing kept that was not checked

- **A bucket for backups is tried before it is kept**, with the write, read and delete that connecting the team's own bucket
  runs (decision 0046), and a schedule is parsed as a cron's is. Either refused keeps nothing and says why. A schedule is
  kept as a `CronSchedule`, so text that never runs cannot be stored.
- **A service's password is a token**, 256 bits of the system's randomness, not an id, which falls back to the clock where
  the system has none to give.
- **A team's limit is counted under one lock**, its key hashed by Postgres: a hash of the program's own may differ between
  two releases of the control plane side by side.

## Changed 21 December 2026: what a template needs before it is Available

A link wrote a URL at `127.0.0.1`, the server's own loopback, which no app reaches (decision 0077), on whichever server the
service was then; it was written for a service that was not running; and Neon's image is a tag, which is whatever its
publisher points it at next. None of it can be met while nothing can be provisioned. It must not be found by the first
team that can.

Held by the code and its tests:

- **Its image is pinned by digest** (`name@sha256:...`). `ServiceTemplate::can_be_provisioned` asks for that as well as the
  status, so changing the status alone provisions nothing, and a test over the catalog fails.
- **An app reaches it by name**, `<service>.services.internal`, at its container's own port. The name is made from the
  service, never handed in, so no address can be written where it goes; the service can move with no variable changed.
- **Nothing is linked to a service that nothing answers for**: one not started yet, stopped, or left half restored.
- **The operations' summaries say that nothing can be provisioned** for as long as nothing can.

Owed by the change that runs services, and to be reviewed with it, before any status changes. What answers each was added on
30 December 2026 (#2081); one is still open in part:

- `<service>.services.internal` answers from the apps linked to the service, on any of the team's servers, over the channel
  between routers, and from nothing else: not another project, not a build, not the server's public address.
  **Answered**: #2152 and #2169, by the tests in the row on what is not linked in `docs/threat-model.md`, section 4.2.
- The service has memory, CPU and process limits of its own. The disk floor (which stops the app that fills a
  server's disk) says so when it is a service it would stop, and what then happens to its data. (Changed 29 December 2026:
  a disk limit of its own was owed here too. Decision 2051 replaces it with the floor of 0185.)
  **Answered**: #2062, `is_listed_held_to_its_limits_and_listened_for_as_an_app_is`; #2078 (decision 2078),
  `one_the_floor_stopped_starts_again_once_the_disk_is_above_twice_the_floor_and_not_before`.
- A server stops a backup or a restore by the end it was given (`ServiceOps`, `Outlives`), and answers with its id.
  **Answered**: #2063, #2072 and #2074, `a_command_is_given_until_shortly_before_the_end_and_none_begins_after_that`,
  `a_restore_that_reaches_its_end_is_stopped_and_what_it_made_is_removed` and
  `a_word_on_any_work_but_the_one_in_hand_changes_nothing`.
- A restore checks the dump against the SHA-256 its record holds before any of it runs, as whoever may write to the bucket
  may have changed it, and runs it as the database's owner, not as its superuser.
  **Answered**: #2074, `a_dump_that_is_not_the_one_that_was_made_is_refused_and_nothing_runs` and
  `a_dump_that_runs_a_program_on_the_server_fails_and_leaves_what_was_there`.
- Draining, moving and losing the server a service is on: what becomes of it and its data, said to the team before.
  **Answered** for a drain, #2097, `a_drain_names_the_services_on_the_server_and_neither_it_nor_its_end_changes_them`; and for
  moving and removing, #2096, `keeps_a_server_a_service_is_on_as_it_stood_and_says_how_to_take_it_elsewhere`; and for
  losing it, #2359, `a_service_just_made_says_that_a_lost_server_takes_its_data_and_that_it_has_no_backup`: the CLI, the
  API's reference, MCP, the dashboard's form and the page on weft.sh say it before anything is kept in the service.
- docs/threat-model.md has a row for services: who reaches one, what a linked app that is taken over reaches through it,
  and what whoever may write to the backup bucket can do.
  **Answered**: #2081, in sections 4.2, 4.3, 4.5 and 5 (23 to 28).

## Changed 29 December 2026: a service with a schedule is backed up by itself

- **What is kept is the next time it is due** (`marketplace_backup_config.due_at`), not the last time it was: a look then
  reads only what is due, whatever the number of teams, and never parses a schedule to find out. Every control plane
  looks once a minute. One takes a service's turn with its row held: it moves the time on past now in the step that begins
  the backup (`specs/tla/ServiceOps.tla`, `OneInAMinute`).
- **Times are passed over, never saved up.** A service that does not run, or that has a backup or a restore in hand, is
  tried again at its next time. After the control plane was away one backup is begun, for all the times it missed.
- **A schedule that was changed counts from the change.** One given again as it was, as with a new key, goes on as it did.
- **One that fails is told in the team's activity log**, once, in the step that ends it, since nobody was there to see it: also
  when its server never said how it ended, which the next look notices. A backup somebody asked for is told to them, and
  makes no entry. So a backup's record says which of the two it is.

## Changed 29 December 2026: the server is told of the work in hand

- **The bucket's key goes to one server, while it needs it**: the one the service runs on, with the backup or the restore in
  hand, and no longer than that is in hand. It is opened each time the server asks, and is in no log line.
- **Work that cannot be handed out has failed at once, with why** (`GiveUp` in `specs/tla/ServiceOps.tla`): the bucket's key
  no longer opens, the service's backups go to another bucket by now or to none, the backup's record does not say its size
  and SHA-256, or the catalog does not say how it is done. It would hold the service until its end, six hours on, and nobody
  would know the reason. The server may run it by then: it stops what it is asked for no more before it begins the next.
- **A backup said to be done without a size and a SHA-256 has failed**: there is no complete one without them.

## Changed 30 December 2026: which server a service goes to

- **The one that is named, or the one with the most free memory** of those that are active, online and run services; of two
  alike the lowest id, as for an app. Free is what apps, booked moves, spreads and other services leave. A server's labels
  say which apps it takes and nothing of services, so they are not looked at.
- **A refusal says what stops each server and what to do**, and writes nothing. A server that was removed is told of only to
  whoever names it. Another team's is answered as one there is not.
- What is read only chooses: the store judges the server again as it writes (`specs/tla/Placement.tla`). One that changed in
  between is looked at again, three times at most.
- **A service's status stays what its server last said.** While that server is offline, the API gives the time of its last
  call (`server_silent_since`) beside it, and the CLI says that nothing is known since.

## Changed 30 December 2026: a service may be backed up to the team's own bucket

- **The key is never copied.** Such a configuration keeps the bucket's place and that it is the team's
  (`BackupKey::Teams`). Each backup and restore opens it with the key the team has for it then, so one the team changed is
  the one used next.
- **An empty text is sealed where the key would be**, counted and sealed again like every other value when
  `WEFT_SECRET_KEY` changes (0176). The release before opens each of them when it starts, and refuses to start with one that
  does not open: with nothing there, a rollback would have stopped the whole control plane.
- **The place is kept, so that nothing goes where nobody sent it.** Once the team has another bucket or none, by its endpoint,
  its name or its prefix, a backup or a restore is refused, one in hand has failed, and each says that the bucket changed.
  A person points the service at a bucket again: everything it holds goes there. Until then the service itself says so, in
  the dashboard, the CLI and the API (`bucket_changed`), as a schedule that stopped is otherwise seen by nobody.
- **What is chosen replaces what was there, the schedule too**, so a schedule is shown (`backup_schedule`), the dashboard's
  form starts from the one it has, and both say that without one a service is backed up only when asked.
- **Whoever can read the team's bucket can read these dumps**, each of the team's servers among them, as each has its key.
  A service that needs them apart is given a bucket of its own. The CLI and the dashboard say so where it is chosen.
- **A row without an access key is one that goes by the team's.** Whether it is one is computed by the database
  (`own_bucket`), so it is right whichever release wrote the row. The release before takes it for one with an empty key.
