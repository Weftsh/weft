# 1243: Minutes are weighed as of when they were read

Date: 2026-12-27. Status: accepted. Adds to 1240 (a pass of the autoscaler reads once for every team) and 0093 (what a
server's load is read from).

## Question

A pass now reads what apps did by the minute, and which of them have their only build where they run, once for every team.
A look goes by that up to five seconds later. What may have changed in between, and what may a look still do by it?

## Decision

- **Minutes are weighed as of when they were read**, not as of the look. A minute that becomes whole between the two may
  have had no row yet, and a server with no row for a minute was idle: a busy one would read as one that has just stopped
  (`a_minute_that_ends_after_the_pass_read_is_not_taken_for_an_idle_one`).
- **The only builds a pass read are for choosing alone.** A move, a drain or a spread reads its app's builds again as it is
  booked, as before (`specs/tla/Autoscaler.tla`, `must-fail-only`;
  `moves_no_app_deployed_from_a_folder_after_the_pass_read`).
- **They are read after the buckets**, for the teams that have none or whose bucket could not be read, and not at all where
  there is no such team.
- What a deployment runs as is read for those with minutes alone, and only where a project's production and previews are
  both placed, never for all a project ever deployed.
