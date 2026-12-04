# 0058: Blobs: an app's files in the team's own bucket, moved by signed URLs

Date: 2026-12-04. Status: accepted.

## Question

The PRD promises "Blob storage: blob API + SDK with signed URLs", under the bucket's `blobs/` prefix, for v1 ("blob API
on the customer's S3, v1 (needs S3)"). Where does a project's file live, how do its bytes move, who may put, read,
list and remove one, and what happens for a team with no bucket?

## Decision

- **A blob is a file a project keeps in its team's own bucket** (decision 0046), at `blobs/<project id>/<path>` under
  the bucket's prefix: an upload, an export, an avatar. Keyed by the project's id, so no two projects' files ever
  share a key. A path is what the app names it, `avatars/ada.png`: parts of letters, digits, `.`, `_`, `-` and `=`,
  separated by `/`, none empty or starting with `.`, at most 900 bytes, so a key can never climb out of its project
  and fits S3's 1,024 bytes with room for the prefix. Wider names (spaces, any letter) would need encoding into keys,
  and are later.
- **The bytes go straight between the client and the bucket.** The control plane signs a URL that lets whoever holds
  it do one thing to one object, and never carries a byte (the PRD: heavy data stays on the customer's side). An
  upload URL is a `PUT`, good for 15 minutes, and replaces what was there; a download URL is a `GET`, good for an hour
  unless asked for between a second and 7 days (S3's own limit). The URL is the credential: it is never logged or
  shown by `{:?}`, and the activity log names the operation and the project alone (its route), never the file's path
  or a URL. A `GET` of a path with nothing there answers 404, from the bucket. Weft sets
  no size limit: S3 takes up to 5 GB in one `PUT`, and larger uploads (multipart) are later. A browser uploading from
  an app's own page needs the bucket's CORS rules to allow that page's origin, which Weft does not set.
- **Four operations**, in the contract like every other (API, CLI, MCP): `blobs.upload` (`POST
  /v1/projects/{name}/blobs` with `path`: the URL to `PUT` to), `blobs.url` (`GET /v1/projects/{name}/blobs/url` with
  `path` and `expires`: a URL to `GET` from), `blobs.list` (`GET /v1/projects/{name}/blobs` with `prefix`: the first
  thousand under it, each with its size and when it was written, sorted by path, and whether more matched) and
  `blobs.delete` (`DELETE /v1/projects/{name}/blobs` with `path`). `weft blobs put <name> --file <file> --path
  <path>` and `weft blobs get <name> --path <path> --out <file>` also move the bytes, so a script never handles a URL;
  `weft blobs url`, `list` and `rm` are the others. `put` and `get` send the file to the bucket themselves, with
  nothing but the URL: the Weft token never goes there. `weft blobs url` prints the URL alone, so a script can hand
  it on (`curl "$(weft blobs url shop --path a.png)"`). A relative `--file` or `--out` is read from the folder the
  command runs in, as a shell's would be. Inside a production app the project's name can be left out, as
  for `weft jobs`: `WEFT_PROJECT` names it.
- **Production's files.** Blobs are production's data, whatever writes them. Members of the team use them, agent
  tokens that reach production do (one that reaches only previews is refused, with why), and so does an app's own
  production key (`WEFT_TOKEN`, decision 0057) for its own project: an app keeps its files with the key it already
  has. A preview's key is refused, because a preview runs any branch's code, and any pull request's: it must not read
  or remove production's files. Per-preview blob stores are later.
- **A team with no bucket is refused**, with how to connect one (`weft storage connect`). The PRD's storage table
  says blobs fall back to "local disk, single server" without S3, while its release table says v1 needs S3. v1
  follows the release table: a local fallback would have the router serve signed URLs from its own disk, and the
  files would be lost when production moved to another server. It is later.
- **Behind a port.** `BlobStore` extends `ObjectStore` with signing a URL for one method on one key, from an instant
  the caller gives (time is injected), and listing with sizes. S3 signs with SigV4 in the query (rusty-s3), as every
  request Weft makes to a bucket already is; the in-memory fake hands out URLs it redeems itself, which the features
  serve over HTTP. One contract suite holds both: what a `PUT` URL stores a `GET` URL returns, neither works for the
  other method or another key, and both stop at their expiry.

## Consequences

- An app keeps files with nothing more than `WEFT_TOKEN`, `WEFT_API_URL` and `WEFT_PROJECT`, which it already has, by
  `weft blobs` or two plain HTTP requests: no SDK is needed, and the dashboard's TypeScript SDK has the operations.
- Nothing about a blob is stored in the control plane: the bucket is the record, so listing is a bucket listing.
- A signed URL cannot be taken back before it expires; keep download URLs short when the file is private.
