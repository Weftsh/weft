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
