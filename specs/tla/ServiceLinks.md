# `ServiceLinks.tla`

## What it models

Links of a team's services to one project (issue #2265, decision 2051; `crates/adapters/postgres/src/marketplace_links.rs`).
In an app every service's name is 127.0.0.1, and the port alone decides which one answers, so of two services on one port
the app reaches one. A link takes the project's row, looks which services the project is linked to, and writes its links and
variables in one step or is refused. Meanwhile another service is linked, unlinked or deleted, the team takes a variable out
(`weft env unset`), the control plane stops in the middle, and the project is deleted, all at any moment.

## What was checked

**Yes**, every CI run that touches a spec: every state of `ServiceLinksMC` (2,457 of them: two services on one port, in
production and preview) and of `ServiceLinksPortsMC` (2,925: one service with a port and two with none, in production).
Seven naive versions must break.

## What `ServiceLinks` claims

- `OneOnAPort`: a project is never linked to two services on one port in one environment. `-shares` holds the project against
  its deletion and not against another link, as the code did: both look, and both write. `-variables` asks for the other
  service's variable, which `weft env unset` took out, and not for its link.
- `NothingOfTheGone`: no link and no variable is written for a project that is gone. `-unheld` holds nothing.
- `NoVariableAlone`, `ARefusalWritesNothing`: a refused link leaves nothing. `-halves` keeps the variables it wrote before
  the look.
- `RefusedForAReason`: a link is refused only for another service, on its port, linked in an environment it was asked for.
  `-everywhere` refuses for the other environment, `-itself` for the service's own link, and `-portless` takes two services
  with no port for two on one.
- `LinkedIsLinked`, `GoneIsGone`: what a link answers is so. `OthersStay`: it takes nothing from another service.
- `Answered`: every link that is asked for ends.

Each service's variables have names of their own here. Two of one name are kept apart by the name as well, and the refusal is
then the variable's: that is the easier case, and the store's contract has it (`crates/testkit/src/marketplace_links.rs`).

Taken as given: what a transaction wrote is seen by nobody before it ends and is gone if it fails, and a look after the
project's row is held sees every link that was written before.

Not modelled: a service's own row, which keeps two links of one service, or its link and its delete, one after the other; a
template whose port a release changes; and a control plane of an earlier release beside this one, which does not look.
