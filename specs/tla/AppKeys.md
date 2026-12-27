# `AppKeys.tla`

## What it models

Production's own key, rotated alone and never one a preview holds (decisions 0187 and 0248;
`crates/domain/src/app_key.rs`, `crates/application/src/{promoting,production_keys}.rs`,
`bins/control-plane/src/http/app_key.rs`): a person rotating the key at any time, which deploys production again,
servers claiming a build of any deployed revision at any time, the first time or again, each reading the project's
generation and then recording it for the revision unless one is recorded, a revision going live once a copy is built
unless production serves a newer one, and a person promoting a preview, promoting one of production's own or rolling
back at any time

## What was checked

**Yes**, every CI run that touches a spec: every state of `AppKeysMC` (8,966 of them: two servers, two rotations) and of
`AppKeysPromotedMC` (3,486: one server, one rotation, three promotes or rollbacks) and of `AppKeysPushedMC` (609: a
person's own deploys among three promotes or rollbacks), with liveness: production never serves an app holding the
previews' key, a promoted preview comes to be served unless a person chose something else since, a promote answers with
a build that will go live, every built copy of a revision holds the key its revision records, so a job delivered with
that key is taken wherever it lands, no revision records a generation ahead of the project's, and after each rotation
production comes to serve an app holding a key the control plane takes. Five shortcuts must break: each claim recording
what it read over what was recorded (a revision rebuilt after a rotation holds the new key beside a copy holding the
old), a rotation that deploys nothing (production keeps the refused key), production pointed at the preview itself, a
promoted preview's build going live over a later choice, and a promote answered with a build that a later deploy passed
over

## What `AppKeys` claims

- `HeldAsRecorded`: every built copy of a revision holds the key its revision records, so a job delivered with that key
  is taken by whichever copy it reaches.
- `NoneAhead`: no revision records a generation the project has not reached.
- `ProductionTakesTheNewKey`: after each rotation, production comes to serve an app holding a key at least that new,
  one the control plane takes, unless a person rolled back or passed over a build.
- `ProductionsKeyIsItsOwn`: no copy of what production serves holds the key every preview holds.
- `PromotedGoesLive`: a promoted preview comes to be served, as production's build of it, unless a person chose something
  else since or a newer one went live.
- `ALaterChoiceHolds`: such a build never takes production from what a person chose after asking for it.
- `AnsweredIsServed`: once nothing is left to build, production serves the build the last promote answered with, or
  something newer that went live or that a person chose since.

A claim reads the project's generation, then records it for the revision unless the revision records one already, and
the copy it builds holds the recorded one: two claims of one revision on either side of a rotation agree.
`AppKeysMC.must-fail-overwrite.cfg` records what each claim read over what was recorded, and the copy holds what it
read: revision 1, built before the rotation, is rebuilt on the second server after it and holds the new key while its
first copy holds the old. `AppKeysMC.must-fail-noredeploy.cfg` rotates without deploying production again: nothing
newer goes live, and production's app keeps the key the control plane refuses. `AppKeysPromotedMC.must-fail-alias.cfg`
points production at the preview itself, whose copies hold the previews' key (before decision 0248).
`AppKeysPromotedMC.must-fail-late.cfg` promotes one of production's own without passing over the build still being made
of a preview: it goes live over what the person chose.
`AppKeysPushedMC.must-fail-reuse.cfg` answers a promote asked again with the build under way, also when production was
deployed after it: that build ends passed over, and the preview is never served. Not modelled: the check itself (a key is taken while its
generation is the project's, which the control plane reads afresh on each call), builds that fail, and an app that served a preview itself before decision 0248, until it is
promoted again (`weft app-key show` says so, as it does of a rollback to a revision from before a rotation).
