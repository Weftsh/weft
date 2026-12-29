# Weft Deploy

Weft Deploy (weft.sh) is a Vercel-simple app platform on servers people bring: any Linux box over SSH, storage in their own
S3. Sign in with GitHub, connect a server, pick a repo, get a URL; every branch gets a protected preview; idle apps freeze.
The hosted version runs only the control plane. Rust, with the dashboard and weft.sh in TypeScript under `web/`. The product
spec is the PRD ("App Platform PRD"): where it and the code disagree, say so and ask. A question it leaves open is answered
in a decision (`docs/decisions/<issue>-*.md`), never silently in code.

This file is read on every call of every agent, so it holds what every change needs and nothing else (`cargo xtask check`
refuses it over 10,000 bytes, decision 0240). Everything else is one `grep` away. A new line here takes the place of one
that fewer changes need, which moves to `docs/working/rules.md`.

## Where things are

| When | Read |
| --- | --- |
| Something fails and you do not see why | `tools/known.sh <word>...`: the known fixes that hold those words, then `docs/solutions/` |
| A command or tool not below | `grep` in `docs/working/commands.md` |
| Whose turn it is, what a label means, what your job is | `docs/working/factory.md` |
| Claiming work, changing a state label | "The scripts" in `docs/working/factory.md` (`tools/factory/`) |
| A new feature, a race, a new crate, a release | `docs/working/flow.md` |
| A new crate, port, vendor, operation or migration | `docs/working/architecture.md`, `architecture.json` |
| Which kind of test, and where it goes | `docs/working/testing.md` |
| What a gate checks, or a change to CI | `docs/working/gates.md` |
| Why a rule below is there | `docs/working/rules.md` |
| Why the code is as it is | `ls docs/decisions \| grep <word>`, then that one |
| Reviewing, security questions, design review | `REVIEW.md`; `docs/threat-model.md` by section |
| A user flow by hand | `ls docs/e2e/47-*` or `grep -il <word> docs/e2e/*.md`, then that one |

## Commands

```sh
cargo xtask check                     # static checks, seconds: green before you push
cargo nextest run -p <crate> <name>   # the tests of what you changed: green before you push
cargo xtask affected                  # every gate a change reaches: CI runs them on the pull request, you need not
WEFT_FEATURE=<file> cargo nextest run -p weft-features --no-capture   # one feature file, step by step
cargo xtask map --write               # after a crate or its description changed
cargo run -p weft-cli -- reference > skills/weft/reference.md   # after an operation changed, with the next line
WEFT_WRITE=1 cargo nextest run -p weft-contracts typescript openapi
sudo env "PATH=$PATH" tools/walk.sh changed   # the app used as people do, where the change reaches (`--list`: only says where)
tools/e2e/up.sh                       # the real programs together, for a walk by hand (down.sh stops them)
```

Once a clone: `git config core.hooksPath .githooks`. Web packages: `pnpm` in `web/`, or `pnpm --dir web` from the root,
which is no workspace: install nothing there.

## Spending few tokens

What a session costs is its context times its calls. Measured over a day here: nine tenths went to agents that each began
with 120,000 tokens, and half of what was written to the cache was written again after a wait.

- **Look, then read.** `grep -n` first, then the function (`sed -n`), never a whole file over 200 lines. Never read whole:
  `CHANGELOG.md`, `docs/threat-model.md`, `docs/openapi.json`, `docs/working/known-fixes.md`, a lockfile.
- **Say little out loud.** Pipe a build or a test through `tail` or `grep`; `git diff --stat` before `git diff`.
- **One change, one session, one small pull request**, merged as soon as it may be. A long branch is paid for at every
  merge.
- **Do it yourself** unless the work is truly apart. An agent gets a brief of a few lines and the files that matter, and
  is one of `.claude/agents/` (`fix`, `review`, `walk`) where one fits. A review reads the diff, once, and what came after it.
- **Never wait inside an agent.** After five minutes its context is paid for again: start the build or the gates in the
  background, end the turn, and be woken.

## Standing instructions

- Work goes up as a pull request. **Wait for its review on GitHub**, however green it is, unless the maintainer directly
  says otherwise: your own agent's pass does not stand in for it. **Only the factory's merger merges**: label it
  `needs-qa` and leave it there (`docs/working/factory.md`). A merge to `main` deploys.
- Said to you twice, or after more than two tries to get past something: write it down (`docs/working/rules.md`, the
  first two sections), in the same turn.
- A red run of any workflow is fixed before anything else, and the maintainer is told of it at once: its cause and the
  green run after it. Never call it a flake without the cause. `tools/ci-wait.sh` after every merge to `main`. Only a
  pull request's check `walk` is not CI: QA reads it.
- A bug fix starts with a test that fails for the bug's reason. Never skip, delete, `#[ignore]` or loosen a test.
- A change to the pipeline leaves it as fast or faster: time it before and after.
- A user-facing change starts as a scenario in `specs/features`; a commit says it: `Changelog: <what a user gets>`,
  and what tries it: `Walk: <area>: <step>` (`tools/walk/areas`) or `Not walked: <why a machine cannot>`.
- What two processes or people can do at once is modelled first (`specs/tla`, `docs/working/flow.md`).
- A new check's tests: the exact text it is for (secrets made up) and its other spellings (`docs/working/gates.md`).
- The names in DNS and `RoutingTable.addresses` are not always a server's own address: edge servers and proxied domains
  (decisions 0086, 0102).
- A team is one customer, a person or an organisation. Nothing is shared between teams (decision 0041).
- What a user can do decides whether a feature is done, not the technology the PRD named. A gap is built, not recorded.
- Carry on through what is left without asking; ask only what the work cannot go on without.
- Asked whether something exists, show it: screenshots at 1280 and 375 pixels, or the command and its output.
- Screens: before designing or changing what a person sees in `web/site`, `web/dashboard` or `web/ui`, load the skill
  `frontend-design:frontend-design` (`docs/working/flow.md`, step 9). Every pixel earns its keep; `@weft/ui` and the
  site's button classes; looked at in pictures at both widths; a design review (`REVIEW.md`) for whatever has something
  to look at. No `web/site/api/*`.

## Architecture

Hexagonal, held by `cargo xtask check` through `architecture.json`: `domain` knows nothing, `ports` knows `domain`,
`application` both, an adapter only those and its vendor, a bin wires them. No I/O, clock or `tokio` in the pure layers;
time and ids come through ports. Files stay under 400 lines, tests beside the code (`<module>_tests.rs` when long). No
`unwrap`, `expect`, `panic!`, indexing or `unsafe` outside tests. Migrations only widen, and one on `main` is never
edited. Every operation is one entry in `weft_contracts::OPERATIONS`, which the API, the CLI and MCP are checked against.

## Map

<!-- weft:crates:start -->
- `bins/agent`: The agent on each customer server
- `bins/cli`: The `weft` command
- `bins/control-plane`: The control plane
- `bins/router`: The edge on each customer server
- `crates/adapters/acme`: CertificateAuthority over ACME
- `crates/adapters/buildah`: ImageBuilder over buildah
- `crates/adapters/cloud`: ComputeProvider over DigitalOcean's
- `crates/adapters/cloudflare`: Dns over Cloudflare's API
- `crates/adapters/config-dockerfile`: ConfigSource for a Dockerfile
- `crates/adapters/config-procfile`: ConfigSource for a Procfile
- `crates/adapters/config-vercel`: ConfigSource for vercel.json
- `crates/adapters/crypto`: Sealer over XChaCha20-Poly1305
- `crates/adapters/digitalocean-dns`: Dns over DigitalOcean's Domains API
- `crates/adapters/fakes`: In-memory fakes for every port
- `crates/adapters/fetch`: ImageFetcher over hyper and rustls
- `crates/adapters/frameworks`: FrameworkDetector over package.json and the lockfile
- `crates/adapters/fs`: Local disk
- `crates/adapters/git`: Source over the git command line
- `crates/adapters/github`: GitHubSignIn
- `crates/adapters/images`: ImageOptimizer over the image crate
- `crates/adapters/nameserver`: Dns as Weft's own name server
- `crates/adapters/postgres`: The control plane's stores on Postgres
- `crates/adapters/posthog`: Analytics over PostHog's capture API
- `crates/adapters/process`: CommandRunner and Runtime over `sh -c`
- `crates/adapters/route53`: Dns over Amazon Route 53's API
- `crates/adapters/runc`: Runtime over runc
- `crates/adapters/s3`: ObjectStore and BlobStore over the S3 API
- `crates/adapters/smtp`: Mailer over SMTP
- `crates/adapters/ssh`: RemoteShell over SSH
- `crates/adapters/stripe`: BillingProvider over Stripe's REST API
- `crates/adapters/system`: Clock and Ids from the operating system
- `crates/adapters/toolchains`: Toolchains over nodejs.org's dist
- `crates/adapters/vercel`: Importer over Vercel's REST API
- `crates/adapters/webrisk`: UrlReputation over Google's Web Risk API
- `crates/application`: Use cases over the domain and ports
- `crates/contracts`: The one contract
- `crates/domain`: Entities and rules with no I/O
- `crates/features`: Runs the user promises in specs/features
- `crates/folders`: Folders a repository
- `crates/fuzz`: Fuzz targets for every parser of what reaches Weft from outside
- `crates/load`: The load suite's own client
- `crates/os`: What the adapters and bins share of the operating system they run on
- `crates/ports`: The traits the application needs from the outside world
- `crates/testkit`: Port contract suites every adapter and fake must pass
- `xtask`: The gate runner

Written by `cargo xtask map --write`; `cargo xtask map | grep <crate>` says more of one.
<!-- weft:crates:end -->
