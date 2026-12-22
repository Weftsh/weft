# 0046: Bring your own S3: one adapter over the S3 API, signed in the URL

Date: 2026-12-03. Status: accepted.

## Question

The PRD keeps everything heavy in the customer's own bucket: build outputs, caches, snapshots, blobs. The
first providers are AWS S3, DigitalOcean Spaces, Cloudflare R2, Backblaze B2 and MinIO, behind one `ObjectStore`
port with an S3 adapter beside the filesystem one. Which library speaks S3 for us, how does a bucket shared with
other things keep Weft's objects apart, and how does a hosted control plane check a bucket a customer names
without being pointed at its own network?

## Decision

- **rusty-s3 signs; ureq sends.** rusty-s3 (BSD-2-Clause) builds SigV4 requests and parses S3's XML and does no
  I/O of its own, so the adapter (`weft-adapter-s3`, the only crate that imports it) sends each request with
  ureq, already in the tree, on tokio's blocking pool. The official AWS SDK would bring its own HTTP stack, a
  runtime and dozens of crates for four calls. Requests are signed in the URL (query-string SigV4, good for 15
  minutes), which every one of the five providers accepts.
- **Addressing follows the endpoint.** An endpoint on `amazonaws.com` reaches a bucket by host name
  (`acme-weft.s3.eu-central-1.amazonaws.com`), as AWS wants for new buckets; any other endpoint by path
  (`https://<account>.r2.cloudflarestorage.com/acme-weft`), which R2, B2, Spaces and MinIO all take.
- **Everything lives under a prefix.** A store is given a prefix (`weft/`, or none) and keeps every key under it,
  so one bucket can hold more than Weft's objects. Listing leaves out anything under the prefix that is not one
  of Weft's keys (`ObjectKey::parse`), and follows continuation tokens to the end.
- **A refusal is named by what it refused.** A 403 is `PermissionDenied` for the operation (put, get, delete,
  list), which is how the credential check names the missing permission, unless S3's code says the signature or
  the key was wrong; a 404 is a missing object, unless S3 says the bucket is missing. Anything else is
  `Unavailable` with S3's status, code and message, never the secret: the store's `Debug` shows only the bucket
  and prefix.
- **A store can be held to the addresses a test accepts** (`S3Store::only_to`). Its resolver keeps only the
  addresses the test passes, each time the endpoint's name is resolved, and it goes through no proxy, which would
  be judged in the endpoint's place. The control plane uses it with the remote images' rule
  (`weft_adapter_fetch::is_public`), so a bucket endpoint can never make the hosted control plane call
  `169.254.169.254` or anything else on its own network. Agents run on the customer's servers and reach whatever
  those servers reach.
- **A bucket is checked before it is kept, and kept sealed.** `weft storage connect` (`PUT /v1/storage`, the
  `connect_storage` tool) takes the endpoint, region, bucket and prefix (`weft` unless given; empty for the whole
  bucket), each checked as typed, and the access key's id and secret: the CLI reads the secret from
  `AWS_SECRET_ACCESS_KEY` or a pipe, never a flag. The control plane writes a probe under `cache/`, reads it back
  and deletes it, and keeps nothing unless all three worked; a refusal names the permission to add. A key that may
  not delete leaves the probe behind, which is the one thing the check cannot clean up. The secret is then sealed
  with the team, endpoint, bucket and access key as its context, so a sealed secret moved to another team or
  another bucket does not open. No read gives it back: `weft storage show` names the place and the key's id only.
- **Weft writes the key's policy.** `weft storage policy --bucket <name>` (`GET /v1/storage/policy`, the
  `storage_policy` tool, and the dashboard beside its form) gives the least-privilege IAM policy for the key, which
  AWS S3 and MinIO take as it is: put, get and delete on `<bucket>/<prefix>/*`, and listing the bucket only under
  the prefix; nothing on any other bucket, and nothing that changes the bucket itself. R2, Spaces and B2 scope a key
  their own way, so for them it says which kind of key to make. The bucket and prefix are held to S3's rules
  before they go into the text, so a name cannot add a statement of its own.
- **One bucket per team.** It is the team's, like its servers (decision 0041); connecting again replaces it, and
  disconnecting forgets it and leaves what is in it where it is.
- **The hosted control plane checks public addresses only.** A self-hosted control plane whose MinIO is on its own
  network sets `WEFT_STORAGE_PRIVATE_ENDPOINTS=1`; the hosted one never does.
- **Servers keep their builds there, and take them back.** Each server's agent asks for its team's bucket with
  every build job (`GET /v1/agent/storage`, which only that team's servers are answered for, secret and all), so a
  bucket connected, changed or disconnected counts from the next job. A build made on a server is packed, once it is
  live, into `images/<project>/<revision>.tar.gz`: a gzipped tar of `weft.json` (the commit and the deploy spec it
  followed) and the checkout under `build/`, without `.git`, with its modes and links kept. A server asked to build a
  revision again (a new data folder, an app placed on it, decision 0036) unpacks that instead of cloning and
  building, so it runs the very build that was deployed, and the repository need not be reachable. The revision's
  variables still come with its job from the control plane, sealed there; Weft never puts them in the bucket, though
  what a build or its app wrote of them into its own folder is in its pack ("Consequences"). A bucket the server cannot
  read is passed over with a line in the app's log, and the revision is built from its commit as before. Unpacking
  writes nothing outside the build's folder: an entry that climbs out is not written, and an archive whose
  `build` or `weft.json` is a link is refused. (Changed 21 December 2026: the app may be running in the folder as it
  is packed, so nothing in it is reached by path (`0221-folders-someone-else-wrote.md`) and each file is packed at
  the size it had when it was opened, whatever is written to it meanwhile; one that grew or shrank made the whole
  archive unreadable. A file with holes is packed as what it stores, and a pipe or a socket is left out.)

## Checked

- The adapter passes the `ObjectStore` contract against a stand-in on a local port that turns away anything not
  signed with SigV4 for its key, pages listings three keys at a time and refuses what a bucket policy would.
- Every signature it makes (put, get, delete and a listing with a prefix and a continuation token, by path at a
  local MinIO-style endpoint, by host at AWS, by path at R2) was compared with botocore's, AWS's own signer, at the
  same instant: all twelve equal.
- Against moto, a local S3: put, get, a listing of 1,005 keys across two pages, a get after delete (nothing), and
  a second delete (done). moto checks no signature on a URL-signed request, and MinIO could not be run in this
  sandbox, so a real provider's check of the signature waits for the on-demand contract job.
- By hand, the e2e stack (e2e flow 25): a deploy of shop left `weft/images/<project>/<revision>.tar.gz` in a moto
  bucket; with srv_a's data folder removed and the repository gone from the GitHub stand-in, srv_a served shop again
  (`shop v1 greeting=hello`), its log saying it took the build from the bucket and nothing was cloned or built. The
  archive held `weft.json` and the checkout, no `.git`, and not the variable's value.
- The policy, written by the real control plane for `weft storage policy`, is accepted by moto's IAM policy
  validator, with a prefix and without. Attached to a user in moto with IAM enforced, its key could put, get and
  delete under `weft/`, and was refused a put outside the prefix, a listing of the whole bucket, a put in another
  bucket and deleting the bucket. moto refused its listing under the prefix too, because it evaluates no `s3:prefix`
  condition (it knows only `sts:ExternalId`); the condition is the one AWS documents for listing one folder.
- By hand, the real control plane and `weft` against moto: connect, show (no secret, as text or `--json`), a bucket
  that is not there, an endpoint with no scheme, no secret given, a piped secret with a prefix, disconnect twice; the
  probe gone after each check. Restarted without `WEFT_STORAGE_PRIVATE_ENDPOINTS`, `127.0.0.1` and
  `169.254.169.254` are refused as "not at a public address" (e2e flow 24).

## Consequences

- A build is kept once it is live, on a thread of its own, so going live waits for nothing; a server that loses
  its folder in the seconds before that builds the revision again from its commit. Snapshots of frozen apps do not
  go to the bucket yet. (Added 22 December 2026: the app runs in the folder that is packed, so what it wrote there in
  those seconds goes along: a pid file, a settings file it writes as it starts. Where the bucket is away, that is what
  it wrote until the bucket takes the build, and a server that takes the build back starts from it. Variables that a
  build puts into its output, or an app into a file as it starts, are in the bucket that way. Every server of the team
  can read them there, one that runs only another project's previews too, and so can whoever else holds the bucket's
  key: the seal says who may put a build there, not who may read it (0227). Nothing from outside the folder can be in
  it. Packing before the app starts would put the packing of every build into its deploy. Leaving out each file newer
  than the build would leave out a page the app replaced and what its start wrote over the build's, and break it where it
  is taken back. Not keeping what an app wrote into would lose a deploy from a folder, which no commit can build again. An
  app that must not find such a file on another server removes it as it starts, or writes it in `/tmp`, which is not
  kept.) Kept builds are never removed: a lifecycle rule on the bucket's `images/` prefix is the
  owner's way to age them out until Weft does.
- A build the bucket does not take when it is made (the bucket down, out of reach or refusing, or the control plane
  unable to say which bucket) is noted on the server, in `<data>/keeping/`, which outlives a restart, and sent again
  each minute while its build is still there, until the bucket takes it or the team has no bucket; a build the bucket
  already holds is not sent again, and nothing is packed while the bucket cannot say what it holds
  (`bins/agent/src/keeping.rs`). Until it arrives, a server that needs it builds the revision from its commit.
- Large objects (a build, a snapshot) move with `put_file` and `get_file`, which stream between a local file and
  the bucket and never hold the object in memory: 50 MB each way through the adapter against moto peaked at 9.6 MB
  of memory. A download is written beside its file and renamed into place once whole. One PUT carries up to 5 GB,
  S3's limit for a single request; multipart upload, for anything larger, is not done yet, and a request may take
  30 minutes. A bucket that has not started answering a request 30 s after it was sent is given up on
  (`ANSWERS_WITHIN`): it is out of reach, or the connection is one the far end has forgotten, and a build that asks
  it for a kept build or cache waits that long, not the half hour. A bucket that stops answering in the middle of
  moving a large object is still waited for until that request's half hour runs out.

## Changed 21 December 2026: what comes back is checked

A build, a build cache and the list of an app's caches are taken back only where the control plane sealed them, which it
does for a server that runs or built that app (decision 0227). A build waiting in `<data>/keeping/` is therefore sent even
when something is at its key already, which may be anyone's; and a live app's build kept before this is sent once more,
sealed.
