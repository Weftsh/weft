# 0159: Functions in `api/` that ask for Bun run on Bun

Date: 2026-12-09. Status: accepted.

## Question

Decision 0134 runs a server made for Vercel, and the server Nitro builds, on Bun when `vercel.json`'s `bunVersion` or
`package.json`'s `engines.bun` asks. Decision 0135 then ran a project's functions in `api/` through Weft's function
host on Node whatever they asked, with a warning on `bunVersion` saying so. On Vercel the same key moves those
functions to its `bun1.x` runtime, so a function written for Bun (one that reads `Bun.version`, or imports `bun:sqlite`)
answered on Vercel and failed on Weft. That is a feature that does less than Vercel's, not a difference to record. When
do a project's functions run on Bun, and how does the deploy know, given that `api/` is read only once the checkout is?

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

## Consequences

- A site whose functions in `api/` ask for Bun deploys with no edits and its functions answer on Bun
  (`specs/features/api-functions.feature`, e2e flow 138). The deployment's running line names Bun beside the package
  manager ("runs on Node 26.14.0 with npm and Bun 1.4.5"), and a rebuild elsewhere asks for exactly that Bun again.
- A deploy that asks for Bun and serves only files still says that nothing of it runs on Bun, on the key that asked.
- A Build Output API function with `runtime: "bun1.x"` in its `.vc-config.json` still runs on Node, with a warning on
  that function (decision 0134): the build output is read once the build has run, after the toolchain was chosen, and
  one host process may hold functions of both runtimes. That is work of its own, and a gap until it is built.
