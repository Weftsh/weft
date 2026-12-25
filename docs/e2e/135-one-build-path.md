# 135. One build path

Every build runs at `/weft/build` in its container (decision 0156), as on Vercel at `/vercel/path0`. The agent is
restarted on the release that does it while acme/vgatsby's production (flow 134) runs a revision built before it, and
acme/nxcache (flow 102) is a project again.

```sh
runc --root /tmp/weft-e2e/data-a/containers/state kill prj_<vgatsby>.<rev>.web KILL   # the agent starts it again
grep -o '"destination": *"[^"]*"' .../bundles/prj_<vgatsby>.<rev>.web/config.json      # its server path and /weft/build
r vgatsby.weft.localhost '/ssr/?name=weft' -D -  # and /dsg/, /new/, '/api/hello/?name=weft': 200 each
git rm --cached public/robots.txt && git commit ... && git push ...   # caches are kept again (flow 134's third build)
$W deploy vgatsby                                 # twice, from the same commit
grep -E "Building (production JavaScript|HTML renderer|Rendering Engines)|Done building" <each build log>
grep -a -o /weft/build <kept>/.cache/webpack/query-engine/0.pack | wc -l
$W projects create nxcache --repo acme/nxcache && $W deploy nxcache   # twice
grep Compiled <each build log>
$W run nxcache 'pwd; find /tmp/weft-e2e -maxdepth 4'
```

Last run 9 December 2026: the old revision came back up with both mounts and `/weft/build` as its working directory,
and served each page (200, `x-rendered-by: getServerData`, "Deferred page", "The new page", `{"hello":"weft"}`). The
first vgatsby build at the one path put back packs that named the old revision's folder; its JavaScript bundles took
7.7 s, its HTML renderer 10.6 s, its rendering engines 22.8 s and Gatsby's build 50 s (every build before: 7.8 to 8.5,
13.4 to 14.8, 26.3 to 29.8 and 57 to 64 s), and the packs it kept named `/weft/build`. The second took 1.2 s, 0.9 s,
4.0 s and 12.7 s, and served the same pages; its 13 packs named `/weft/build` 136,708 times and a revision's own
folder 90 times, all in two packs and all older entries for three revisions built before the change, which webpack had
not dropped. nxcache's first build compiled in 3.8 s, from nothing, and kept packs naming `/weft/build` alone; its
second put `.next/cache` back and compiled in 1.1 s, and served `/` (200). `weft run` printed `/weft/build`, found
`.next`, `node_modules` and Next.js 15.5.7, and its container held nothing under `/tmp/weft-e2e` but the toolchain it
was given.

## Last run

- Date: 2026-12-09
- Flow: One build path (decision 0156): acme/vgatsby's revision built before it, its container stopped, comes back up seeing its build at `/weft/build` and at its server path and serves its pages, SSR, DSG and function (200); its first build at `/weft/build` keeps webpack packs naming `/weft/build`, and its second takes Gatsby's JavaScript bundles in 1.2 s (7.7 s), its HTML renderer in 0.9 s (10.6 s), its rendering engines in 4.0 s (22.8 s) and Gatsby's whole build in 12.7 s (50 s); acme/nxcache's second build compiles in 1.1 s (3.8 s); `weft run nxcache` runs in `/weft/build` and sees none of the agent's data
- Result: Pass
