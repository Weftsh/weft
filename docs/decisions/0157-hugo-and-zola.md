# 0157: Hugo and Zola, fetched and checked as Node is

Date: 2026-12-09. Status: accepted.

## Question

Decision 0145 left Hugo, Jekyll, Middleman and Zola out of the presets, because they build with programs that are not
Node packages, and a server would have to fetch and check those programs as it does Node (decision 0090). A Hugo or
Zola site that deploys on Vercel was served on Weft as the files of its repository, so it answered 404: the
conformance corpus (decision 0131) has two such folders, Vercel's own Zola examples. How does a server get these
programs, at which version, and how does it know they are what their publishers published?

## What Vercel does

Read from the published `@vercel/static-build` 34.0.0 and `@vercel/frameworks` 3.35.1 (read, never run):

- Its Hugo preset is a repository whose `config.yaml`, `config.toml` or `config.json` holds `baseURL`; it builds with
  `hugo --gc` into `public`, or the folder the config's `publishDir` names. Its Zola preset is a `config.toml` that holds
  `base_url`; it builds with `zola build` into `public`. Neither installs anything unless there is a `package.json`.
- Every Hugo build fetches Hugo, at the version `HUGO_VERSION` names, else 0.58.2, from Hugo's GitHub releases: the
  extended build where Hugo publishes one for the machine, else the standard one. It reads the release's
  `hugo_<version>_checksums.txt`, but only to find the file's name: it checks no sum.
- Zola is fetched only when `ZOLA_VERSION` names a version, from Zola's GitHub releases, for x86-64; with none, the
  build image's own Zola runs (`frameworks.json` says 0.13.0).
- Either is fetched whenever its variable is set, whatever the framework, and goes first on the build's `PATH`.

## Decision

- **Hugo and Zola are presets**, detected as Vercel detects them, in its order (Hugo after Create React App's presets
  and before Brunch; Zola after Brunch and before Vite), with or without a `package.json`. Hugo is also found by
  `hugo.toml`, `hugo.yaml` and `hugo.json` holding `baseURL`, the names Hugo gives its config since 0.110, which
  Vercel's detector misses: there, such a repository is served as its files, which is no site. Hugo builds into the
  `publishDir` its config names, else `public`. With a `package.json`, its package manager installs first and its
  `build` script, if it has one, builds, as on Vercel.
- **The program is part of the build's toolchain.** The build asks for its preset's program, or for any whose variable
  the build's variables set (`build.env` and the project's variables, which a build sees, decision 0144), at the version
  `HUGO_VERSION` or `ZOLA_VERSION` names, else at Vercel's default: Hugo 0.58.2, Zola 0.13.0. A version that is not
  three numbers fails the build, saying so. The agent fetches it for the server's processor (Vercel builds on x86-64
  alone; Hugo and Zola publish for ARM servers too), keeps it in `toolchains/<hugo|zola>/<version>` as it keeps Node,
  and puts its folder first on the build commands' `PATH`. The deployment says it, "runs on Node 22.11.0 with npm and
  Zola 0.19.1", and a rebuild of that revision fetches the same release.
- **Checked before it is kept.** Hugo's archive against its release's `hugo_<version>_checksums.txt`, as Node's against
  `SHASUMS256.txt`. Zola publishes no sums: its archive is checked against the SHA-256 digest GitHub keeps for each
  release asset, read from GitHub's API, and, for a release older than those digests (GitHub has kept them only for
  assets uploaded since June 2025), against a sum Weft pins in the agent, which a release of the agent carries under
  Weft's signature (decision 0089). The pins were taken from GitHub's own assets on a GitHub runner by the `pins` heavy
  suite (`tools/program-pins.sh`), which reads every pinned asset again, and fails on any that changed, each time it
  runs. Its first run (9 December 2026, run 48223298891) found 30 archives GitHub keeps no digest of, every Linux build
  from 0.5.0 to 0.20.0 (for aarch64, only 0.20.0: the releases before it publish no `aarch64-unknown-linux-gnu` build),
  and 20 it does, from 0.21.0 on. A release with neither a digest nor a pin is refused, saying why. Only the
  program itself is taken from the archive, never through a link, and nothing is kept of a download that does not
  match.
- **The version variables are no secret.** Weft hides every value of a project's variables from build logs and from
  what a failed deployment says; the values of `HUGO_VERSION` and `ZOLA_VERSION` name a release, and the log says
  which release it fetched, so they are shown, as `WEFT_API_URL` and `WEFT_PROJECT` are. A value another variable holds
  too is still hidden.
- **Where they come from**: `https://github.com` and `https://api.github.com`, unless the agent is told
  (`WEFT_GITHUB_RELEASES`, `WEFT_GITHUB_API`; a `file://` folder laid out as GitHub's addresses are, for tests and for a
  server that reaches no GitHub).

## Not yet

- Jekyll and Middleman build with Ruby and the gems a `Gemfile` names, many of which compile native code as they
  install. Vercel's build image has Ruby and a compiler; a server would need both, fetched and checked. Until then they
  are not presets, and a repository that uses one names its build command and output directory itself. (Since decision
  0158 they are, built on Ruby's official image, pinned by its digest.)

## Consequences

A server that builds a Hugo or Zola site reaches github.com and the host it sends release downloads to, and, for Zola,
api.github.com, which answers 60 unauthenticated requests an hour from one address: each release is fetched once per
server and kept, so that is one request per new release. A Zola release published from now on is checked by GitHub's
digest with no change to Weft; one from before June 2025 that Weft does not pin needs a pin added, by the `pins` suite.
