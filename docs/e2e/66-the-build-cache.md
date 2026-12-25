# 66. The build cache

The stack and app of flow 62, built again from this tree: an in-memory control plane on :4790, srv_nx's agent running
builds and apps in containers with its data in `/tmp/wn`, its router on :8090, and acme/shop, the Next.js 15.5 app with
no deploy config. A second commit changed the home page's heading.

```sh
weft projects create shop --repo acme/shop; weft deploy shop      # then push a commit and deploy again
weft deploy shop --branch feature
weft env set shop VERCEL_FORCE_NO_BUILD_CACHE 1 --environment production; weft deploy shop
du -sh /tmp/wn/cache/<project>/*/*
```

The first build's log began "started from nothing: no build of this project has kept anything yet"; `npm install` took
8 s. Afterwards `/tmp/wn/cache/<project>/production/home`, `nobody`'s, held npm's `~/.npm` (168 MB) and `kept/.next/cache`
Next.js's webpack and SWC caches (48 MB). The second build, of the new commit, said "started from what production's last
build kept on this server" and "put .next/cache back as the last build kept it"; `npm install` took 6 s, and the router
then served the new heading. A preview of `feature` said "started from what production's last build kept on this server,
as previews have kept nothing yet", and left `previews/` beside `production/`. With `VERCEL_FORCE_NO_BUILD_CACHE=1` set
for production, the next build said "started from nothing, as VERCEL_FORCE_NO_BUILD_CACHE says", installed in 8 s, and
production's `kept` went back from 54 MB to that build's 48 MB.

Then with a bucket: the stack started afresh with `WEFT_STORAGE_PRIVATE_ENDPOINTS=1`, a bucket `acme-weft` in moto
(flow 24) connected with `weft storage connect`, and the same project made again. The first build started from nothing
(`npm install` 9 s); a second after the build was kept in the bucket, `weft logs shop` said "kept what this build keeps
for the next one in the team's bucket", and the bucket held `weft/cache/<project>/production.tar.gz`, 162.5 MB, beside
the build's own 194.6 MB. With `/tmp/wn/cache` removed, the next deploy's build said "started from what production's
last build kept in the team's bucket" 2 s after the deploy was made, put `.next/cache` back, and installed in 6 s. With
it removed again, a preview of `feature` said "started from what production's last build kept in the team's bucket, as
previews have kept nothing yet", and the bucket then held `previews.tar.gz` too. No packed file was left in the cache
folder. Last run 5 December 2026.

## Last run

- Date: 2026-12-05
- Flow: The build cache, with the real Next.js app of flow 62: the first build started from nothing and kept npm's downloads (168 MB) and `.next/cache` (48 MB); the next put `.next/cache` back and installed in 6 s against 8; a preview started from a copy of production's, a build with `VERCEL_FORCE_NO_BUILD_CACHE=1` from nothing; with a moto bucket, what each build kept reached it a second after the build, and a server with no cache took production's from it for a production build and for a preview
- Result: Pass (decision 0079)
