# 0131: The vercel.json conformance corpus, a heavy suite that a release waits on

Date: 2026-12-08. Status: accepted.

## Question

The PRD, under "Host config compatibility": "Conformance corpus: a few hundred public repos that ship a vercel.json,
deployed nightly and on every release candidate. Any drop in pass rate blocks a release; the GA target is that at least
90% deploy with no edits." The vercel.json adapter is held to its schema and its unit, property and feature tests, and
`weft-features` deploys the projects its scenarios make; nothing deployed real projects made for Vercel. What is the
corpus, how is one entry judged, where does it run, and how does a drop block a release?

## Decision

- **The corpus is every folder holding a `vercel.json`, outside `node_modules`, in the public repositories
  `tools/conformance/sources.tsv` names**, each read at the commit it pins and below the path it gives. It starts with
  Vercel's own examples (`vercel/examples`, and `examples/` in `vercel/vercel`): projects written to deploy on Vercel as
  they are, across frameworks, features and `vercel.json`'s keys. How many entries they hold is the first run's to say. Adding a
  repository is a line in that file. An entry is named by its repository and folder (`github.com/vercel/examples#<folder>`).
- **Each entry deploys with no edits, as production, on this tree built as a release and run as a server runs it**: a
  control plane with its data in memory, an agent and a router (`tools/conformance-test.sh`). The agent is handed the
  repository a Deploy button would clone for the entry: the nearest workspace around its folder (a folder holding
  `pnpm-workspace.yaml`, `nx.json`, `lerna.json` or a `package.json` with `workspaces`, never the source's top), at the
  repository's top, with the entry's folder as the project's root directory; or else the entry's folder alone, at the
  top. So an app in a monorepo builds beside the packages it uses, as on Vercel, and a build reads nothing of the other
  examples. (Until 8 December 2026 every entry was its folder alone, and the four apps of microfrontends' monorepos
  failed with pnpm's "--workspace-root may only be used inside a workspace".) An entry **deployed** when its build is ready within ten minutes and the
  router then answers its address with the app's own answer: any status under 500 that is not the router's "No app is
  deployed". Each outcome goes to `results.tsv` with why not (the reason its deployment failed, or else the build's last
  line), which is the list of what to build next.
- **A drop is an entry `tools/conformance/deployed.txt` lists that does not deploy**, and it fails the run; so does an
  entry listed there that has left the corpus, which a person takes out. Entries that deploy and are not listed are
  printed, to add in a commit with the run that showed them. The pass rate is reported against 90 in 100. Holding the
  entries rather than the rate means a new repository in the corpus that deploys badly lowers no bar, and one entry that
  stops deploying is named, whatever the rest do. A listed entry that fails is deployed once more before it counts as a
  drop, and the judge names every entry that needed it with why its first try failed: the first full run on GitHub
  dropped `solutions/reuse-responses` because its own Next.js prerender once read its cache file empty ("Unexpected end
  of JSON input"), and the same commit deployed it when the job ran again. An app's own race must not stop a release at
  random; a second failure in a row is a drop.
- **It runs in the heavy suites** (`heavy.yml`, `-f suites=conformance`), in ten parts side by side, each a runner of
  its own deploying every tenth entry, then judged together. Not on a push: each entry installs its own dependencies from
  the network, and the corpus takes hours of a runner. Its scenario is `specs/features/conformance.feature`, tagged
  `@conformance`, whose steps the script says as it holds them (`crates/features/src/scripted.rs`).
- **A release waits on it**: the Release workflow's first job refuses a commit on which the heavy suites' conformance
  judge has not passed. That is "every release candidate". "Nightly" is a schedule, which the CI budget leaves to the
  maintainer (decision 0114): until they agree to one, it runs when started.
- **The first run pins the corpus**: `sources.tsv` starts at `HEAD` and the script prints the commit each repository
  was at; those commits and the entries that deployed are written into the two files in a commit after it.

## Consequences

- What a project made for Vercel needs and Weft lacks shows up as an entry with its reason, before a
  person trying to move finds it.
- A release now needs a heavy run on its own commit: rename `## Unreleased` in `CHANGELOG.md`, push, run the heavy
  suites with `suites=conformance` on it, then start the release.
- Netlify, Render, Fly and Railway, when their adapters arrive, each get a corpus of their own the same way (PRD: "its
  own conformance corpus").

## Where it stands

On 9 December 2026 (heavy run 48236119488, at `8a9f81f`), 76 of the 96 entries deployed: 79.2%, under the 90% the PRD
sets for general availability. Each of the other twenty was read for why, from the job's log and, where that cut the
reason off, from a run by hand of the entry alone. None found a difference to Vercel for Weft to build:

- **Seven use `services`** (`services/*`, `websockets/flask-ai-chat` and `fastapi-ai-chat`, `container-images/demo`):
  several services from one repository, which the PRD puts after v1. Each is refused with that reason.
- **Seven need values their own Deploy button asks for** (its `env=`), which the corpus does not give: API keys for
  Moralis (`solutions/mint-nft`), ConfigCat, Upstash, Optimizely, Split and PostHog (`edge-middleware/*`), and a
  Neptune graph (`solutions/aws-neptune-analytics`).
- **Two need a database their Deploy button adds** (`products` of `postgres` and `redis`): `storage/postgres-sveltekit`
  imports `POSTGRES_URL` from SvelteKit's `$env/static/private`, which fails its build when unset, and
  `storage/kv-redis-sveltekit` builds and answers 500 with no Redis to reach.
- **Four fail against the dependencies their own lockfile pins**, which a Vercel build installs the same way:
  `solutions/web3-authentication` and `web3-data-fetching` stop at TypeScript errors in their own pages;
  `framework-boilerplates/storybook` pins Storybook 7.6's Next.js framework beside Next.js 16, which no longer has the
  `next/config` it requires ("Cannot find module 'next/config'"); and `solutions/platforms-slate-supabase` imports
  `/fonts/stylesheet.css`, which its `public/` does not hold and Next.js 16's Turbopack refuses ("server relative
  imports are not implemented yet"), besides the keys its Deploy button asks for.

So what holds the rate down is what the corpus is: with `services` built, 83 of 96 would deploy. The target stays the
PRD's; reaching it needs the corpus to give its entries the values their Deploy buttons ask for, or `services`, which
waits for the PRD to bring it forward. A failed entry's whole build log is kept in the run's artifact
(`log/<project>.build.log`), and the job's log folds a stack trace's frames, so the error above them shows: the last
fifteen lines it printed until then were storybook's frames alone.
