# 95. Image and page caches in the team's bucket

With `up.sh`'s stack started with `WEFT_STORAGE_PRIVATE_ENDPOINTS=1` and a moto bucket `e2e-weft` on 127.0.0.1:5056
connected (prefix `weft/`), a static `site` with a photo and vercel.json's `images` sizes, and `nxcache`, a Next.js 15.5.7
app whose home page shows `/photo.png` through `next/image` and whose `/isr` page (`revalidate = 5`) prints when it was
rendered:

```sh
$W projects create nxcache --repo acme/nxcache && $W deploy nxcache && ready nxcache
r site.weft.localhost '/_vercel/image?url=/photo.png&w=64&q=75' -H 'Accept: image/webp'   # 200 image/webp, 160 B
r nxcache.weft.localhost '/_next/image?url=%2Fphoto.png&w=64&q=75' -H 'Accept: image/webp' -D -   # MISS, then HIT
r nxcache.weft.localhost /isr     # the build's render (10:03:49), then, 5 s on, a new one (10:04:13)
tools/e2e/down.sh; rm -rf /tmp/weft-e2e/data-a; tools/e2e/up.sh   # a server that lost its disk
```

A minute after the requests, both logs said "keeps its cached images and pages in the team's bucket, for any server that
takes it", and boto3 found the router's image at `weft/image-cache/prj_…/rev_…/router/sha256-….webp` (160 bytes),
Next.js's at `.../next/<key>/60.<expiry>.<etag>.webp` (76 bytes), and `weft/isr/prj_…/rev_…/app/isr.html`, `isr.meta` and
`isr.rsc` (4414, 118 and 2907 bytes), each listed in its area's `manifest.json` with its size and time; none of the
pages the build had prerendered. Started again on an empty data folder, nxcache's log said "took the build from the
team's bucket: nothing was cloned or built", then "took its caches from the team's bucket: 4 files", and site's "1 file",
12 s after the stack went down; the router's image was in `data-a/image-cache/` before any request, and answered 200 with
the same 160 bytes. Next.js answered its image `STALE`: from the restored file, whose 60 s had run out (a missing one is
`MISS`). The bucket then still kept the images Next.js had replaced, because only files a server had seen in a pass were
removed; files put back now count as seen (`a_server_that_took_the_caches_removes_from_the_bucket_what_its_app_then_removes`).
With the agent rebuilt, wiped and started again: "took its caches from the team's bucket: 5 files", and the first answer
of `/isr`, a second later, was the page rendered at 10:07:46 on the server before the wipe (`STALE`, so rendered again
behind it), not the build's. After an image request and the next pass, the bucket kept one image, the one Next.js had just
made, beside the three page files. No log of the stack, nor `weft logs` of either, held `X-Amz-Signature`,
`X-Amz-Credential` or `wak1.`. Last run 7 December 2026.

## Last run

- Date: 2026-12-07
- Flow: Image and page caches in the team's bucket (decision 0106): with a moto bucket, a Next.js 15 app's optimised image and a page it rendered again, and the router's optimised image of a static site, in the bucket a minute later, none of the build's prerendered pages with them; the server's disk wiped and the stack started again: both builds and their caches taken from the bucket before the apps started, the router's image on disk before any request, Next.js serving its image from the restored cache and, first, the page as it was last rendered before the wipe; the images Next.js then replaced gone from the bucket at the next pass, after a fix; no log holding a signed URL or an app key
- Result: Pass, after a fix
