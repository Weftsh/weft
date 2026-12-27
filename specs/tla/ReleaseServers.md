# `ReleaseServers.tla`

## What it models

The pull requests that move the hosted servers, opened by several calls at once from a branch each (`servers`, `servers
--back` and `section` in `tools/factory/release.py`): each reading which are open, opening its own, reading again and
saying which is to be closed, and gone after any of these, while anybody calls again

## What was checked

**Yes**, every CI run that touches a spec: every state of `ReleaseServersMC` (40,578 of them: two that go forward, a way
back and a section, one of them gone midway) and of `ReleaseServersWaysBackMC` (2,685: two ways back and one that goes
forward, two of them gone midway). Two naive versions must break: no second look after opening, and each call keeping
its own

## What `ReleaseServers` claims

- `OneOfTwoIsToBeClosed`: of two open pull requests that change the same lines, an answer or a text named one as to be
  closed once both callers have their answer.
- `OneStays`: the one to keep is never named: the newest way back, and without one the first that goes forward. So the
  answers never close them all.

`ReleaseServersMC.must-fail-once.cfg` looks only before it opens: two calls at once open two, and nothing names either.
`ReleaseServersMC.must-fail-others.cfg` has each call close what is not its own: a way back is closed too.

Taken from GitHub: a list of the open pull requests has every one that was opened before it was asked for, and a later pull
request has a higher number. Several calls for one branch are `ReleaseSection`'s. Not modelled: one that is merged or closed
meanwhile. The merger does not read the answers: whoever called closes what they name.
