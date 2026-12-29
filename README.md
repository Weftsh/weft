# Weft Deploy

[Site](https://weft.sh) · [Docs](https://weft.sh/docs) · [Quick start](#quick-start) ·
[Self-hosting](https://weft.sh/docs/self-hosting) · [Changelog](CHANGELOG.md) · [Roadmap](ROADMAP.md)

Weft is a self-hosted alternative to Vercel, Netlify and Heroku that runs your web apps on your own Linux servers. Sign
in with GitHub, connect a server, pick a repository, and get a URL. Every push deploys, and every branch gets a preview
deployment that only your team can open.

Idle previews freeze and wake on the next visit, so one small server holds many projects. Weft is source-available
([FSL-1.1-ALv2](LICENSE.md)): run all of it yourself for free, or use the hosted control plane with your own servers.

![A project in the Weft dashboard: its production address, that it is up, and its three deployments, a running preview for each of two branches above the one in production, each with its commit, its address and what it runs](docs/images/dashboard-project.png)

> **Status: released.** The hosted Weft is live: the site and docs at [weft.sh](https://weft.sh), the
> dashboard and control plane at [app.weft.sh](https://app.weft.sh). What this page describes works today and is
> tested end to end ([docs/e2e.md](docs/e2e.md)).

## What you get

- **Deploys from GitHub.** Push a branch and it builds on your server. Next.js, Astro, SvelteKit, Nuxt, Remix,
  React Router, Vite and Node servers need no config: Weft reads `package.json` as Vercel does. A `vercel.json`,
  Procfile or Dockerfile works too.
- **A preview for every branch**, behind GitHub sign-in, linked from its pull request. Share links for reviewers
  without GitHub, and bypass tokens for CI and coding agents.
- **Production on your own domain**, with HTTPS certificates the server gets for itself, and rollbacks in one command.
- **Many apps on one server.** Previews nobody is using freeze, and wake on the next visit.
- **Scaling.** A busy app gets more copies on its server. Connect a DigitalOcean, Hetzner or Vultr account and Weft
  adds and removes servers there for you.
- **The rest of a platform**: encrypted environment variables, logs, metrics, uptime checks, crons, background jobs,
  file storage in your bucket, a firewall and rate limits, and alerts by email.
- **One API, three ways in**: the web dashboard, the `weft` command line (`--json` on every command), and an MCP
  server, from the control plane or the CLI, so coding agents can deploy and debug as you do.

## Quick start

### Hosted

The quickest way to start is the hosted Weft: [weft.sh](https://weft.sh) introduces it, and you sign in with GitHub at
[app.weft.sh](https://app.weft.sh). Weft runs the control plane, and your apps run on your
servers. Sign in with GitHub, connect a server (or let Weft create one in your cloud account), and pick a repository.
It is $5 a month including two servers, $3 for each server after that, and needs no card until your first app is live.

### Self-hosted

Run the whole thing yourself, for free. On a fresh Ubuntu 24.04+ or Debian 13+ server:

```sh
curl -fsSL https://github.com/Weftsh/weft/releases/latest/download/self-host.sh | sudo bash
```

This installs the control plane with Postgres, connects the server to itself so it can run apps too, and prints the
dashboard's address. Apps are named under `<server address>.sslip.io`, which needs no DNS set up, until you give
Weft a domain of your own. [Self-hosting](docs/self-hosting.md) covers GitHub sign-in, DNS, email and updates.

### Deploy an app from the command line

Install the `weft` command (Linux on x86-64 or arm64, or macOS on Apple Silicon):

```sh
curl -fsSL https://github.com/Weftsh/weft/releases/latest/download/install.sh | sh
```

Then point it at your control plane (`https://app.weft.sh` for the hosted one), connect a server, and deploy:

```sh
export WEFT_API_URL=https://<your control plane>
weft login                                    # sign in with GitHub in the browser
weft servers connect 203.0.113.10             # prints the line that adds Weft's SSH key to the server
weft servers install <server id>              # checks the server, then installs Weft on it over SSH
weft projects create shop --repo acme/shop
weft deploy shop                              # builds on your server and makes it live
weft deploy shop --branch feature/login       # a preview of a branch
```

`weft --help` lists every command. The dashboard does all of this in a browser.

## How it works

```
  dashboard · weft CLI · MCP ──▶  control plane      accounts, projects, deployments (Postgres)
                                      ▲
                                      │  each server's agent dials out to it
  ┌─ your server ─────────────────────┴────────────────────────────────────┐
  │  agent    builds each deploy, runs each app in a container of its own  │
  │  router   serves HTTPS, checks preview sign-in, freezes and wakes apps │
  └────────────────────────────────────────────────────────────────────────┘
```

- The **control plane** keeps accounts, projects and deployments. It never runs your code, and if it goes down your
  apps keep serving.
- On each server, the **agent** dials out to the control plane, builds deploys, and runs every app in a container
  with its own memory and CPU limits. The **router** beside it serves HTTPS and decides who may reach each app.
- SSH is used only to install Weft on a server, look after its key there, and take Weft off again. With a bucket
  connected, builds and files are kept in your own S3-compatible storage.

## Learn more

- [The Weft guide](docs/guide.md) ([on weft.sh](https://weft.sh/docs/guide)): servers, deploys, previews, domains,
  scaling, and every other feature, with the commands for each.
- [Self-hosting](docs/self-hosting.md) ([on weft.sh](https://weft.sh/docs/self-hosting)): your own control plane, GitHub
  sign-in, DNS, email, releases and updates.
- [Reference](skills/weft/reference.md) ([on weft.sh](https://weft.sh/docs/reference.md)): every operation, with its
  command, MCP tool and HTTP route.
- [OpenAPI document](docs/openapi.json): the HTTP API, for generating a client; every control plane serves it at
  `/v1/openapi.json`.
- [For coding agents](skills/weft/SKILL.md): a skill that teaches an agent to deploy, read failures and fix them.
- [`@weftsh/app`](web/app-sdk/README.md): files in your bucket and background jobs, from your app's own code.
- [Decisions](docs/decisions/): why Weft works the way it does, one short record per choice.
- [End-to-end runs](docs/e2e.md): each core flow in a file of its own, how to run it by hand with the real programs, and
  what its last run showed.

## Contributing

Weft is a Rust workspace with the dashboard and website in TypeScript. `cargo xtask gates` runs every check CI runs.
[CONTRIBUTING.md](CONTRIBUTING.md) is how to make a change and sign the [contributor licence agreement](CLA.md);
[CLAUDE.md](CLAUDE.md) is the working guide for people and agents in one page, and [docs/working/](docs/working/) the rest
of it: the architecture, how a change goes from idea to `main`, the testing standards and the gates. What changed in each release is in [CHANGELOG.md](CHANGELOG.md),
and what is built and left to do in [ROADMAP.md](ROADMAP.md).

## License

Weft is available under the [Functional Source License, Version 1.1, ALv2 Future License](LICENSE.md)
(FSL-1.1-ALv2), a source-available license: the code is open to read, and you can use, modify and
self-host it for any purpose other than offering a competing commercial service. Each release becomes
available under the Apache License 2.0 two years after it is published.

Contributions are welcome. Your first pull request adds your GitHub login to `.github/cla-signatures.txt`, which
signs the [contributor licence agreement](CLA.md).
