# 134. A framework's cache folders, and Vercel's 5 GB

acme/vgatsby (flow 126) is deployed twice from the same commit, with the project's cache emptied first, then once from
a commit that adds `public/robots.txt` (`git add -f`: Gatsby's `.gitignore` leaves `public` out).

```sh
$W deploy vgatsby                          # wait for it: deployments list says running
grep -E "started from|put .* back" /tmp/weft-e2e/data-a/builds/prj_*/<rev>.build.log
du -sh /tmp/weft-e2e/data-a/cache/<prj>/production/{home,kept}
$W deploy vgatsby                          # the same commit again
grep -E "started from|put .* back|added [0-9]+ packages|run queries" <its build log>
mkdir -p public && echo "User-agent: *" > public/robots.txt && git add -f public/robots.txt && git commit -m ...
git push -q /tmp/weft-e2e/git/acme/vgatsby.git HEAD:main   # a14f874
$W deploy vgatsby && grep "commit holds" <its build log>
r vgatsby.weft.localhost /robots.txt       # 200, User-agent: *
```

Last run 9 December 2026: the first build said "started from nothing: no build of this project has kept anything
yet" and kept 991 MB of home (npm's downloads and its metadata, the site having no lockfile) and 201 MB of `.cache` and
`public`; the agent at 1 GB had dropped all of it after the same build. The second said "started from what production's
last build kept on this server", "put .cache back as the last build kept it" and "put public back as the last build kept
it"; npm added its 1,343 packages in 1 minute (4 the first time), Gatsby ran no query again (`run queries in workers`
0/0 against 4/4) and the whole build took 2 min 12 s against 4 min 45 s. Gatsby's webpack steps took as long as before:
the packs in `.cache/webpack` hold the build's absolute folder, which was the revision's own on Weft, so each build
wrote them afresh (until flow 135). The third build said "the commit holds public, so its framework's caches are neither put back nor
kept", ran its 4 queries, left the kept folders as the second build had kept them, and served the committed
`robots.txt`.

## Last run

- Date: 2026-12-09
- Flow: A framework's cache folders and Vercel's 5 GB (decision 0155): acme/vgatsby's first build starts from nothing and keeps npm's downloads (991 MB) and Gatsby's `.cache` and `public` (201 MB), past the old 1 GB and within 5 GB; its second puts both folders back, its npm install takes 1 minute where the first took 4 and its queries are not run again; a commit that holds `public/robots.txt` is built as it is, its log saying "the commit holds public, so its framework's caches are neither put back nor kept", and serves that file
- Result: Pass
