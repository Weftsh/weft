# 213. A removed preview's build leaves the team's bucket

The control plane looks as it starts and every ten minutes, and deletes what a team's bucket holds of a removed preview,
once more a day later (decision 0258). On the stack started with `WEFT_STORAGE_PRIVATE_ENDPOINTS=1` and a bucket in moto
connected as in [flow 25](25-builds-kept-in-the-teams-bucket.md). `node tools/e2e/s3.mjs` does as well: the bucket
`acme-weft` at `http://127.0.0.1:4714` with the access key id `AKIAWEFT`, listed with
`curl 'http://127.0.0.1:4714/acme-weft?list-type=2&X-Amz-Credential=AKIAWEFT/'`:

```sh
$W deploy site; $W deploy site --branch feature/login; $W bypass create site
r <each address> '/_vercel/image?url=%2Fphoto.png&w=64&q=75' -H 'x-weft-protection-bypass: <token>'     # cached, and sent within a minute
$W blobs put site --file a.txt --path <the preview>/a.txt
curl 'http://127.0.0.1:5056/e2e-weft?list-type=2'      # before
$W previews remove site feature/login                  # then ten minutes, or start the control plane again
curl 'http://127.0.0.1:5056/e2e-weft?list-type=2'      # after: nothing of the preview but the blob; production's is all there
```

For the last pass, put an archive at the preview's key again, and take a day off its `revisions.bucket_first_at`: at the
next look it is gone, and `bucket_last_at` is set. The walk's area `storage` does the first pass on a database of its own.

Last run 28 December 2026: see below.

## Last run

- Date: 2026-12-25
- Flow: A removed preview's build leaves the team's bucket (decision 0258): `tools/factory/stack.sh up` on Postgres with moto, apps as plain processes, site from acme/site, production and a branch `feature/login`, two images of each asked for in WebP. The bucket held 12 objects of the project: two builds, two manifests and four cached images, two build caches, a blob under the preview's id, and one at the preview's build's key outside `weft/`. `weft previews remove site feature/login` said "1 deployment."; after the control plane's look as it started again, the preview's build, manifest and two images were gone, and the other eight objects were there. With a day taken off the first pass and an archive put at the preview's key again, the look ten minutes later deleted it and noted the last pass. Production answered as before, and `weft deployments list` had the preview as `removed`.
- Result: Pass
- Date: 2026-12-28
- Flow: The first pass alone, with `tools/e2e/s3.mjs` as the bucket: one image of production and of the preview asked for, and a blob under the preview's id. The listing had the preview's build, manifest and image beside production's; after `weft previews remove site feature/login` and a start of the control plane those three were gone, and the blob, both build caches and all of production's were there. Before it, shop was deployed with no bucket: with the stand-in as it was, its listing was answered 404 and the build stayed away; with the one that lists, the build was in the bucket at the agent's next look, within a minute
- Result: Pass
