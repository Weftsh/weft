# 0227: Nothing a server takes from the team's bucket is run or built from unless the control plane sealed it

Date: 2026-12-21. Status: accepted.

## Question

Every server of a team is handed the bucket's key (decision 0046). Three things the servers keep in it come back as
code: a revision's build, which another server unpacks and runs in place of building it (decisions 0036, 0072, 0094);
what a project's builds keep for the next one, which is the next build's home folder (decision 0079); and an app's
caches, put back beside its code in `.next/server` (decision 0106). What tells an agent that what it takes back was put
there by a server that runs or built that app?

## Decision

- **A seal per object.** Before a server keeps one of those objects it takes its SHA-256 and asks the control plane to
  seal it (`POST /v1/agent/seals`: the object's key, the digest, the size, and the job that made it, if one did). The seal
  is an Ed25519 signature, with the key the control plane already signs preview grants with (decision 0014), over the
  object's key, its digest and its size. The server writes it at the end of the object itself, one line of a fixed
  length, so the two are put and replaced together and never apart.
- **Checked by whoever reads it.** `GET /v1/agent/storage` names, beside the bucket, the public keys whose seals count
  (`keys`: two of them while the control plane's secret key changes, decision 0176), and an agent asks it each time it is
  about to use the bucket. What it reads back is digested again and checked against them. Only then is there something to
  unpack: `archive` unpacks a build or a cache from a `Checked` file alone, and only `sealed.rs` makes one, so an object
  with no seal, another object's seal or a seal of another key is left where it is. The agent's `TeamBucket` hands out
  nothing else of the bucket, and the rule pack's `archive-opened-unchecked` finds an archive opened anywhere but there.
- **Nothing larger than it may be.** What is held whole is read up to a most and one byte more, which `ObjectStore`'s
  `get_at_most` is given by whoever asks: 8 MB for a manifest, and for a cached file the size its sealed manifest gives. A
  manifest larger than that is none the control plane sealed: it counts for nothing, and the app's next one is written over
  it. An archive goes to disk, and no more than 5 GB of it: S3's own most for an object sent in one request, as each of
  these is, and what a project's build cache is dropped at (decision 0155). A build or a cache that packs to more is not
  sent, and its log says so. The seal at an archive's end is not looked at first: it says which object it is of only
  beside the digest of everything before it, so a look at it alone would refuse nothing that was made to pass. An archive
  is refused before anything of it is unpacked; the revision is then built here and not fetched again. A build whose
  `weft.json` would be more than an agent reads back (32 MB) is not kept. What an agent stopped mid-way leaves, archives
  half fetched, packed or unpacked, goes as the next one starts.
- **Sealed for the app's own servers.** The control plane seals an object for a server that its project's production or
  previews, whichever the object is of, is placed on, moving to or spread to (a promoted preview's build and caches are
  of both, `Revision::runs_as`); or for the server that holds the build job
  named, or finished it in the last day, for that project, that environment and, for a build, that revision. So a build
  server keeps what it built and nothing else, a preview server has no say in production's build or cache, another team's
  server is told the same as for a project there is not, and a removed server is refused as it is on every route.
- **An app's caches, by their list.** An app's cached files are many and change by the minute, so each is not sealed: the
  manifest that lists them is, and it holds each file's digest. Of the folders Next.js renders its pages into, which hold
  the build's code as well, only what it renders is sent or put back (`.html`, `.rsc`, `.meta`, `.body`, and `.json` that
  is not a build manifest): code is not a cache, even one its own server lists.
- **What is not sealed is built again.** A build that is not taken is made from the deployment's commit (one deployed
  from a folder has none, and is refused: decision 0096), a build with no
  cache starts from nothing, and an app with no caches starts without them. The deployment's log says which, and why:
  `could not take the build from the team's bucket, so it is built here: nothing says the control plane sealed it`.

## What was there before, and versions apart

- **Kept before this.** An object from an older agent carries no seal and is not taken. So that a live app does not go
  back to being built from its commit for good, a server sends the build of each app routed to it again once, one a
  minute, after its agent is upgraded, and again when the control plane's key has changed: `<revision>.kept` beside the
  build holds the key its copy was sealed under, and is written beside one that packs to more than is kept, or that the
  control plane will not seal for this server, which would only be refused again. A build whose app has written files of its own into it since is left out, since what is there now
  is not the build that was deployed: another server builds that one from its commit, until the app's next deploy. One
  deployed from a folder has no commit to be built from (decision 0096), so where the bucket holds no sealed copy of it
  another server refuses it and says why: it goes on where it runs, and moves, spreads or fails over to another server
  again from its next deploy on.
- **An older control plane** names no keys. A newer agent then keeps its objects as an older one did, and takes none
  back: each server builds what it lacks from its commit, as with no bucket, until the control plane is upgraded.
- **An older agent** looks for no seal until it is upgraded; the seal after an archive does not trouble it (gzip ends
  before it), and a sealed manifest reads to it as none, so it starts without those caches. Nor does it seal what it keeps
  there itself: an app that moves or spreads between a server still on that release and one past it starts with an empty
  page and image cache on the other, and renders them again, until both are upgraded.

## Why

- **A signature, not a digest the control plane holds.** The control plane could have remembered each object's digest and
  sent it with the work. That is a row for every build, cache and minute of caches, for as long as the bucket keeps them;
  and the row and the object change at two moments, so a server that reads between the two is told the wrong digest of a
  good object. A seal in the object is put with it, and the control plane keeps nothing.
- **A signature, not a MAC.** Whoever can check a MAC can make one. Every server checks, so every server could forge, and
  a removed one would keep the key it had. With a signature a server holds only what checks.
- **One type for all three.** `KeptObject` says which object this is and where it is kept, for the control plane that
  decides who may keep it and the agent that reads it; the next thing kept to be run is one more case of it.

## What this does not do

- **A seal says what an object is, not that it is the newest.** An earlier version of a project's build cache or of an
  app's cached pages, sealed when it was made, still counts. A revision's build has one version, or a few of the same
  commit.
- **A server is trusted with the apps it runs.** One that runs an app can keep whatever it likes as that app's build, as it
  can serve whatever it likes as that app; and a build server can lie about what it built for another. What such a server
  kept before it was removed stays sealed: deploy its apps again, or change the control plane's secret key.
- **The bucket's key still opens the bucket.** It reads every build, and reads, writes and deletes an app's blobs
  (decision 0058). Removing a server does not take the key back; the bucket's owner makes a new one.

`specs/tla/BuildServers.tla` has any server of the team write over what the bucket keeps at any time: the app's server
runs only what a server built from the revision (`RunsOnlyWhatWasBuilt`), and the deploy ends all the same;
`must-fail-unchecked` runs whatever is there.
