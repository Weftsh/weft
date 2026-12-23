# 0096: A deploy from a folder: packed by the CLI, uploaded where the team keeps its data, built like a clone

Date: 2026-12-06. Status: accepted. Changed 21 December 2026: what a team's folders may take of the control plane is
bounded, and an archive is looked up before any of it is read (see the end).

## Question

The PRD, "Lessons from Heroku": "Deploy is one verb. `git push heroku main` was the whole story. Ours: push to GitHub,
or cli deploy from any folder." `weft deploy` builds a branch or a commit that a server clones from GitHub, and
decision 0036 left "a deploy from a folder that has no commit" for later. How does a folder on someone's machine,
committed or not, a git checkout or not, reach the server that builds it, without its bytes living in the control
plane ("Postgres holds control-plane state only. Everything heavy lives with the customer"), and with a team that has
no bucket ("With no S3 connected, deploys, previews and rollback work from local disk")?

## Decision

- **`weft deploy <project> --folder <dir>`** packs the folder, uploads it and deploys it, in one command. The branch
  is `--branch` or the project's production branch, as for `weft deploy`: production's by default, a preview with
  `--branch feature/login`. The deployment has no commit; everything else (variables, placement, routing, the build's
  rules, its logs) is a deploy's like any other.
- **What is packed.** In a git checkout, what `git add -A` would commit: the tracked files as they are on disk and the
  untracked ones git does not ignore (`git ls-files --cached --others --exclude-standard`), with deleted ones left out,
  so `.gitignore` decides. Anywhere else, every file but `.git`, `node_modules`, `.weft` (a link's file, decision 0033)
  and `.env` or `.env.*` files: variables belong in `weft env`, and a secret in a file would reach the build. A
  folder in a checkout that git would take nothing of (a build's output it ignores, `weft deploy --folder dist`) is
  packed by those rules too, as git has nothing to say of it. Links are
  packed as links; a socket or a pipe is left out. The archive is a gzipped tar of the files under `build/`, as Weft
  packs a build cache (decision 0079). At most 100 MB packed: a larger folder is refused before anything is sent,
  saying what to leave out. The CLI says how many files it packed and how large the archive is.
- **The upload** is its own operation, `uploads.create` (`POST /v1/projects/{name}/uploads` with the archive's `bytes`
  and `sha256`), in the contract like every other. It answers an upload id (`upl_…`) and where to `PUT` the archive,
  good for 15 minutes:
  - **With the team's bucket** (decision 0046): a URL signed for one `PUT` of `uploads/<project id>/<upload>.tar.gz`
    under the bucket's prefix. The bytes go straight to the bucket, as a blob's do (decision 0058), and never through
    the control plane.
  - **Without one**: `/v1/projects/<name>/uploads/<upload>` on the control plane, sent with the caller's own token
    (an agent token for the project's previews may send one, as it may deploy one), never under an idempotency key. The control plane
    takes exactly `bytes` and checks the `sha256` as it stores it, and holds it only until the server that builds it
    has fetched it: the deploy's build is over, or an hour has passed.
- **The deploy names it**: `deploy` takes `upload` in place of `commit` (both is refused). The control plane refuses
  an upload that is another project's, has not arrived whole (the bucket's object is not its size; the control plane
  holds nothing for it), was deployed already (one upload is one deploy), or was made more than 50 minutes ago.
- **The server builds it like a clone.** The build's work carries a URL to fetch the archive from (a `GET` signed
  for an hour, or `/v1/agent/uploads/<upload>` on the control plane, with the agent's own token, for a server of the
  upload's team only), its size and its sha256. The agent fetches it beside its checkout and checks both before it
  opens it, then unpacks it into the checkout: nothing outside it (no `../`, no absolute path, nothing through a
  link), no setuid, setgid or sticky bit, every folder 0755 as git checks one out (git keeps no folder's mode, and an
  entry's own could leave a folder the agent may not list or remove), at most 1 GB and 100,000 entries unpacked, so a
  small archive cannot fill the server (Changed 21 December 2026: and at most 8 MB of what an archive says of one file,
  its name among it, and 4 KB an entry over them all, which count for nothing in its files' sizes). Its log says "unpacked the folder uploaded for this deploy: N files", and the build goes on as from a
  clone; a build server can build it ahead (decision 0094) the same way. The server reports no commit. A folder that
  does not hold the project's root directory is taken as that directory, and the log says so: `weft deploy --folder .`
  works from the top of a monorepo and from inside `apps/web` alike.
- **Afterwards** the upload goes from wherever it was once the build has ended (ready, failed or skipped): the bucket's
  object or the control plane's copy, then its record. One nobody deployed goes an hour after it was made, and one
  whose build never said it ended (its leases ran out) a day after, swept by the control plane's half-minute loop: the
  archive first, then the record, so a removal that fails is found and tried again at the next pass. A deploy marks
  the record by one compare-and-set before its revision is made, which refuses an upload deployed already or made
  more than 50 minutes ago (well within its hour, so control planes whose clocks differ by minutes still never race
  the sweep), and the URL the archive is sent to works for 15 minutes, so the sweep never races a deploy or an upload
  still on its way. `specs/tla/FolderUpload.tla` holds all of this, with four naive versions that break. A team that
  lets go of its bucket keeps what is in it, uploads included: the control plane can no longer reach it.

## Why

- One command and one archive keep "deploy from any folder" one verb, and the archive's rules are `git add -A`'s,
  which a person already knows; outside git, the rules leave out what is never meant to ship.
- An upload is a blob that a deploy reads: the bucket and its signed URLs are already where a team's heavy data lives,
  and the control plane signs and never carries. Without a bucket there is nowhere of the customer's for the CLI to
  reach, since a server dials out and takes no uploads; holding the archive in the control plane until its build has
  fetched it is the least that works, and it is gone as soon as it has served.
- Checking the size and sha256 on the server means a server builds exactly what the person packed, whichever way it
  came. Limits on what unpacks keep a crafted archive from filling a server that also runs other apps.

## What this gives up

- Without a bucket, the archive passes through the control plane and is held there for minutes. A hosted operator
  who wants none of a team's code on its side asks teams to connect a bucket first.
- A deployment from a folder has no commit, so it is never built again from source on another server (decision
  0036): it lives on the server that built it, and moving its app to another server needs the folder deployed again.
  With a bucket its build is kept there (decision 0046), and any server takes it from there: see the amendments.
- No incremental uploads: each deploy sends the whole archive, as `git push` of a new repository would. Uploading only
  what changed (Vercel hashes each file) is later.

Amended 22 December 2026: that any server takes such a build from the bucket is not so yet. A build is
taken from the bucket only inside a build job, and a server that lacks a deployment is given one only where the
deployment has a commit to build again (decision 0036), so a deployment made from a folder runs only on the server it
was first deployed on, with a bucket or without one. That is a gap, not the intent: a server is to be told to take such
a build from the bucket, and to refuse the job, never to clone the branch in its place, where the bucket lacks it.

Amended 23 December 2026: that gap is closed. For a team with a bucket, a server that lacks a deployment made from a
folder is given the same rebuild job as for any other, with no commit in it, so such an app moves, spreads and fails
over as one deployed from a commit does.

- **Taken, never made.** The agent takes the build from the bucket, checked against its seal (decision 0227). Where the
  bucket lacks it, its seal is not good, or the bucket cannot be read, the job fails and says which, and nothing is
  cloned. A move onto that server is then cancelled with those words, and the app goes on where it was; otherwise the
  server asks again in the next ten-minute round (decision 0039), since the copy is sent on a thread of its own and
  again each minute until the bucket takes it.
- **Only an agent that says so is asked** (`takes_folders`, with every call). One from before would clone the branch.
  No job is queued as such an agent asks, and one queued before a server went back to an older release is refused as it
  is claimed.
- **With no bucket nothing changed**: only the server that built it runs it.
- **A promote places production as before**, with the previews, whose server has the build for certain.

`specs/tla/Rebuild.tla` has a revision with no commit, whose copy comes to the bucket late or never and which any server
of the team may write over: the server runs only what was deployed, and has it once the copy is there to stay
(`RebuildFolderMC`); `must-fail-branch` builds the branch instead.

## Changed 21 December 2026: what folders may take of the control plane

The review of this date found that the control plane read up to 100 MB of any archive before it looked the upload up,
and kept as many archives of a team with no bucket as it cared to send: any token could fill the memory, or the
database, that every team shares.

- **Looked up first.** The project, and the upload with what it still waits for, are found before a byte of the
  archive is read. A `Content-Length` that is not the upload's size is refused unread, and one that lies is refused at
  the first byte past its size.
- **A share for each team.** The control plane keeps at most 20 folders of one team at once, and 500 MB of them,
  counted in the statement that keeps the record, under a lock of the team's, so uploads asked for at once never pass
  it together. A record whose 15 minutes ran out with nothing sent counts for nothing. `uploads.create` answers a
  409 that says to wait for the team's builds, or to connect a bucket, which has no such limit.
- **Room in memory.** An archive is whole in memory as it is checked and stored, and as it is handed to the server
  that builds it. All of them together take 400 MB at most, and one team's 200 MB; another waits its turn unread, up to
  a minute, then is told to come back (503). An answer keeps its room until its last byte has left.
- **The next route.** `cargo xtask check` lists every place a program of Weft's raises axum's limit on a request's body
  or reads one whole, with who may call it and what bounds it (`xtask/src/security/body_limits.rs`): a new one fails
  the check until it is listed.

## Changed 21 December 2026: packing runs nothing the folder names, and packs nothing outside it

Three ways a folder from someone else could turn `weft deploy --folder` against the person who runs it:

- **Its git settings ran.** A clone brings no `.git/config`, but a repository can commit a bare repository of its own as
  ordinary files, and git, asked about that folder, takes its settings, whose `core.fsmonitor` is a program to run.
  The CLI starts git in one place (`bins/cli/src/git.rs`), told to take no bare repository it was not pointed at and to
  run no monitor and no hook.
- **A linked folder led outside.** Git lists the files it tracks in `assets/` though `assets` has since become a link to
  `~/.ssh`, and each was packed through it. A path with a link on the way to it is not packed; a link itself is still
  packed as a link.
- **A failing git packed what `.gitignore` leaves out.** Where git could not read the checkout (an owner it does not
  trust, a broken `.git`, no git installed), the folder was packed as one outside git, secrets it ignores included. In a
  checkout, that is now refused with git's own words. A folder outside any checkout is packed as before.

## Changed 21 December 2026: the sweep takes a turn for each team

The sweep read every upload made in the last hour, of every team, and removed the stale ones one after another, so each
team's waited for the bucket of the team before it.

- **Only what is due is read** (`UploadStore::due`): 500 a pass, 50 of one team's at most, each team's oldest first,
  a turn for each team.
- **The control plane's own copies go first, then each team's bucket beside the others'**, 32 teams at once, with 20
  seconds for all a pass asks of one bucket. What did not go is found again at the next pass.
- The passes over each team's edge and autoscaler, which waited on one team's cloud before they came to the next, go
  side by side the same way (`bins/control-plane/src/side_by_side.rs`; ast-grep's `teams-looked-after-in-turn` holds
  it).
