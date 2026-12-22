# 0159: Functions in `api/`, and a build output's, that ask for Bun run on Bun

Date: 2026-12-09. Status: accepted.

## Question

Decision 0134 runs a server made for Vercel, and the server Nitro builds, on Bun when `vercel.json`'s `bunVersion` or
`package.json`'s `engines.bun` asks. Decision 0135 then ran a project's functions in `api/` through Weft's function
host on Node whatever they asked, with a warning on `bunVersion` saying so. On Vercel the same key moves those
functions to its `bun1.x` runtime, so a function written for Bun (one that reads `Bun.version`, or imports `bun:sqlite`)
answered on Vercel and failed on Weft. That is a feature that does less than Vercel's, not a difference to record. When
do a project's functions run on Bun, and how does the deploy know, given that `api/` is read only once the checkout is?
And a Build Output API function whose `.vc-config.json` names `runtime: "bun1.x"` ran on Node too, with a warning, where
Vercel runs it on Bun: the build output is read only once the build has run, after its toolchain was chosen, and one
output may give some functions to Bun and others to Node.

## Decision

- **The same keys, read the same way.** `bunVersion`, or `engines.bun`, judged as decision 0134 judges them (a range
  that allows a release of Bun 1; `engines.node` beside `bunVersion` keeps Node), moves a project's functions in `api/`
  to Bun, as Vercel moves them. The Bun is the newest Bun 1 on the npm registry, fetched beside the package manager and
  checked against the registry's integrity, as for a server (decision 0134); a project whose package manager is Bun
  fetches nothing more.
- **The function host is the same script, started by `bun`.** The web process becomes
  `WEFT_API=.weft/api-functions.json exec bun .weft/function-host.mjs`. The host, `functions.mjs` and the helpers Vercel
  gives a Node function (decision 0135) already run under Bun, as the server host's do; TypeScript functions are Bun's
  own to load, so the type-stripping hooks stand aside where `globalThis.Bun` is set. Every function of the project runs
  in that one process, as on Vercel every function of a project runs on the one runtime `bunVersion` names.
- **Decided once the functions are found.** What a deploy asks for is settled before the checkout is read
  (`run_on_bun`), and a deploy with no web process of its own (files, perhaps functions) waits: once `api/` is read
  (`settle_bun`), a web process that is the function host moves to Bun and Bun is fetched, and a deploy that found no
  functions keeps the warning decision 0134 gives files, which now says Weft runs functions in `api/` on Bun as well.
  A web process of its own (a server made for Vercel, Nitro's, or any other) was judged before, as decision 0134 says,
  and is left as it was; functions beside a server made for Vercel run in its process (decision 0136), so on Bun where
  it does.
- **A build output's functions go where each asks.** A function whose `.vc-config.json` names a `bun` runtime is Bun's,
  and one naming any other runtime but edge is Node's, as on Vercel each function names its own. An output whose every
  such function is Bun's starts its function host with `bun`
  (`WEFT_FUNCTIONS=.vercel/output/functions exec bun .weft/function-host.mjs`); one with both starts it with `node`,
  and the host hands each request for a Bun function, whole, to the same host started with `bun` beside it, once the
  first such request comes. The two speak over a Unix socket in a folder of the app's temporary directory that only
  the app's user can open (made with `mkdtemp`, mode 0700), never a port another app on the server could reach around
  the router; the name of the socket reaches Bun in a variable it deletes as it reads it, and a stop sent to the app
  stops Bun and removes the folder before the app ends. A Bun that stops is started again on the next request; one
  that cannot start answers 502, and the project's logs say why.
- **Bun is fetched once the build has run.** The build output is read after the build, so its Bun is fetched then
  (`bun_to_fetch`): exactly the toolchain the build ran on, with the newest Bun 1 added, checked as before, and the
  deployment's toolchain is that one, so the running line names Bun and a rebuild elsewhere asks for it again. A
  toolchain that already has Bun, or whose package manager is Bun, fetches nothing more.

## Consequences

- A site whose functions in `api/` ask for Bun deploys with no edits and its functions answer on Bun
  (`specs/features/api-functions.feature`, e2e flow 138). The deployment's running line names Bun beside the package
  manager ("runs on Node 26.14.0 with npm and Bun 1.4.5"), and a rebuild elsewhere asks for exactly that Bun again.
- A deploy that asks for Bun and serves only files still says that nothing of it runs on Bun, on the key that asked.
- A build output whose functions ask for Bun (`runtime: "bun1.x"`) deploys with no edits and they answer on Bun, its
  Node functions beside them on Node (`specs/features/build-output.feature`, e2e flow 139). The warning that such a
  function runs on Node is gone.
- A deployment that mixes both runs two processes for its functions once a Bun function has been asked for, in the
  one app's container and its limits; one that gives every function to Bun runs one.

Changed 22 December 2026: a Bun that ends in the middle of an answer, as one short of memory may, left that answer open,
its visitor waiting for a rest that never came and the request counted as under way. It is cut off now, as a function
host cuts off its own (decision 0148), and the project's logs say so. One that ends before it has answered is a 502 that
says where to look. `cargo xtask check` refuses `.pipe` in the scripts written beside a build, as it says nothing of a
stream that stops. A visitor who leaves stops nothing on Bun either, as decision 0023 says.
