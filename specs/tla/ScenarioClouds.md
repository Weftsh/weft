# `ScenarioClouds.tla`

## What it models

The cloud account a dashboard scenario connects, beside the autoscaler (`noClouds` in
`web/dashboard/tests/steps/fixtures.ts`): scenarios one after another in one team, each connecting an account whose
autoscaler is on and turned off a call later or left on, the test server going quiet, and passes that read the account
at any time and add a server any time after, to whichever account is there by then; a server the scenario makes, removed
in two steps by it or its clean-up, and passes that finish it between the two

## What was checked

**Yes**, every CI run that touches a spec: every state of `ScenarioCloudsMC` (122 of them), with liveness. Four naive
versions must break: turning the account off and nothing else, an account that stays on after its scenario, a scenario
that fails for a server a pass finished, and one that knows only the servers it removed itself

## What `ScenarioClouds` claims

- `OnlyItsOwn`: a scenario's account never holds a server the autoscaler added, whenever its pass falls and however long
  the pass takes.
- `NotBlamed`: no scenario fails because a pass finished a server the scenarios asked to be removed, whether the pass
  fell between the two steps of the removal or wrote so only once the next scenario had begun.
- `Ends`: a scenario does not wait for the autoscaler.

`ScenarioCloudsMC.must-fail.cfg` turns the account off a call after it is connected, and a pass falls between the two.
`ScenarioCloudsMC.must-fail-kept.cfg` has the test server call in first and leaves the account after the scenario: a pass
reads it once the server is quiet, and adds its server to the next scenario's account.
`ScenarioCloudsMC.must-fail-counted.cfg` fails a scenario for anything the autoscaler did, a server it finished too, as CI
did. `ScenarioCloudsMC.must-fail-forgotten.cfg` has each scenario know only the servers it removed itself: a pass that
writes late fails the next one.

Taken as given: a pass's two reads, of the account and of the servers, are less than half a minute apart. The end of each
scenario holds the steps to `OnlyItsOwn`: it fails if the activity log says the autoscaler did anything since it began but
finish such a server (`web/dashboard/tests/scenario-clouds.test.ts` holds it to both). Since each scenario has a control
plane of its own (`web/dashboard/tests/anew.mjs`), nothing here reaches the next one: the model allows more than happens.

Not modelled: `End` has every account go, but the clean-up leaves one that holds a server whose cloud has not said
whether it made it (`unsaid` in `web/dashboard/tests/scenario-clouds.ts`), as Weft removes neither for ten minutes. No
claim depends on it going: its autoscaler is off (`connectAs`), so no pass adds a server to it, no pass settles that
server before those ten minutes are over, and `anew` ends the control plane before the next scenario.
