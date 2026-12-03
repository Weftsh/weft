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
- **One bucket per team.** It is the team's, like its servers (decision 0041); connecting again replaces it, and
  disconnecting forgets it and leaves what is in it where it is.
- **The hosted control plane checks public addresses only.** A self-hosted control plane whose MinIO is on its own
  network sets `WEFT_STORAGE_PRIVATE_ENDPOINTS=1`; the hosted one never does.

## Checked

- The adapter passes the `ObjectStore` contract against a stand-in on a local port that turns away anything not
  signed with SigV4 for its key, pages listings three keys at a time and refuses what a bucket policy would.
- Every signature it makes (put, get, delete and a listing with a prefix and a continuation token, by path at a
  local MinIO-style endpoint, by host at AWS, by path at R2) was compared with botocore's, AWS's own signer, at the
  same instant: all twelve equal.
- Against moto, a local S3: put, get, a listing of 1,005 keys across two pages, a get after delete (nothing), and
  a second delete (done). moto checks no signature on a URL-signed request, and MinIO could not be run in this
  sandbox, so a real provider's check of the signature waits for the on-demand contract job.
- By hand, the real control plane and `weft` against moto: connect, show (no secret, as text or `--json`), a bucket
  that is not there, an endpoint with no scheme, no secret given, a piped secret with a prefix, disconnect twice; the
  probe gone after each check. Restarted without `WEFT_STORAGE_PRIVATE_ENDPOINTS`, `127.0.0.1` and
  `169.254.169.254` are refused as "not at a public address" (e2e flow 24).

## Consequences

- Servers do not use the bucket yet: builds and snapshots move to it in the next steps, and until then a server
  that lacks a build makes it again from the commit (decision 0036).
- Large objects (a build, a snapshot) move with `put_file` and `get_file`, which stream between a local file and
  the bucket and never hold the object in memory: 50 MB each way through the adapter against moto peaked at 9.6 MB
  of memory. A download is written beside its file and renamed into place once whole. One PUT carries up to 5 GB,
  S3's limit for a single request; multipart upload, for anything larger, is not done yet, and a request may take
  30 minutes.
