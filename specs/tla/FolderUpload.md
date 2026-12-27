# `FolderUpload.tla`

## What it models

One folder's upload, deployed from the CLI (decision 0096; `crates/domain/src/upload.rs`,
`crates/application/src/uploads.rs`): the archive sent by a URL that stops working within the hour, several deploy
requests naming it at once through two control planes, each marking the record deployed by compare-and-set, the build
fetching the archive and removing it then its record once over, and the control plane's sweep removing an upload nobody
deployed after its hour or one whose build never ended after a day, the archive first, then the record, a removal that
fails tried at the next pass

## What was checked

**Yes**, every CI run that touches a spec: every state of `FolderUploadMC` (672 of them: three deploy requests, a sweep
that may fail, the project deleted at any moment). Five naive versions must break: a deploy that checks then sets, a
deploy that takes an upload past its hour, a sweep that removes the record before the archive, a URL that works past the
hour, and a deletion of the project that deletes the record

## What `FolderUpload` claims

- `OneDeploy`: one upload is one deploy, however many requests name it at once.
- `BuildFindsItsArchive`: the build of a deploy made from an upload finds its archive, unless the build never ended
  within a day, which the sweep then ends for it.
- `NothingLeaks`: once an upload's record is gone, so is its archive: nothing is left in the team's bucket (or the
  control plane) with nothing to find it by.

A deploy marks the record as deployed by one compare-and-set that also refuses an upload past its hour; the sweep
takes an upload only once it is stale (an hour, undeployed; a day, deployed), and removes its archive before its record,
so a removal that fails leaves the record for the next pass to find. `FolderUploadMC.must-fail.cfg` checks, then sets:
two requests both read the upload as not deployed, and both deploy it. `FolderUploadMC.must-fail-unfenced.cfg` deploys
an upload past its hour: the sweep has just taken its archive. `FolderUploadMC.must-fail-unordered.cfg` removes the
record first: a failed removal of the archive leaves it behind. `FolderUploadMC.must-fail-lingering.cfg` lets the URL
the archive is sent to work past the hour: the archive lands after the sweep removed it, and is left behind; so the
URL lasts 15 minutes, and the control plane refuses an upload sent to it later than that. Deleting the project leaves the
record to the sweep: in `FolderUploadMC.must-fail-forgetful.cfg` it goes with the project's other rows, and the archive,
sent already or by that URL after, stays for good.
