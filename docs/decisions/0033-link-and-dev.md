# 0033: `weft link` and `weft dev`

Date: 2026-12-02. Status: accepted.

## Question

The PRD's CLI lists `link` and `dev`, and its local dev line says "cli dev runs the app with a portless named
URL that mirrors preview naming". Neither existed: every command named its project, and nothing ran an app on
a developer's machine. How does a folder know its project, and what does `weft dev` run, with what?

## Decision

- **`weft link [project]`** writes `.weft/project.json` (`{"project": "shop"}`) in the folder. Without a name it
  finds the project from the folder's GitHub remote (`origin`, HTTPS or SSH) and where the folder sits in the
  repository (a project's root directory), and says what to do when no project, or several, match. Commands
  find the link from any folder below it, as git finds its repository.
- **The everyday commands may leave the project out where a folder is linked**: `deploy`, `dev`, `logs`,
  `deployments list`, `rollback`, `env list` and `env pull`. Those that take more than a project (`env set
  KEY value`, `promote <project> <id>`) still name it: a positional left out there could be misread.
- **`weft dev`** runs the command a deploy of the folder would find for development: `vercel.json`'s
  `devCommand`, else the framework's `dev` script (the same resolution builds use). It runs in the folder with
  the developer's own environment, the project's preview variables (pulled with their token, as `env pull`
  does) and `PORT`, and prints the app's output as it comes.
- **The URL is named like the preview**: `http://<branch>--<project>.localhost` (`<project>.localhost` on
  the production branch), since `*.localhost` reaches this machine in browsers and curl. It has no port when
  `weft dev` can listen on port 80 (macOS lets anyone; Linux lets root, or a lowered
  `net.ipv4.ip_unprivileged_port_start`), forwarding it byte for byte, WebSockets included, to the app's port;
  otherwise the URL carries the app's port.

## Why

- A link file in the folder, not in the user's config, follows the checkout and can be committed for a team.
- Reusing the deploy's own resolution means `weft dev` runs what the preview will build from, and a
  `devCommand` that works on Vercel works here.

## What this leaves for later

- One port 80 for several apps at once: the first `weft dev` holds it; the others print their port. A shared
  local proxy, routing by name, would give each its portless URL.
- Installing dependencies first: `weft dev` assumes the folder is set up as its own `dev` script expects.

## Changed 21 December 2026: a link is never written through

`weft link` wrote `.weft/project.json` in place, so a checkout that commits that file, or `.weft`, as a link chose which
of the person's own files it replaced. It is written beside its place under a name nobody can guess and renamed into it,
which replaces a link and not what it leads to, and a `.weft` that is a link is refused. All the CLI writes goes that way
(`bins/cli/src/whole.rs`).

## Changed 21 December 2026: another person's setting steers nothing on this machine

`weft dev` gave every preview variable to `sh` and to all it starts. In a deploy they act inside the app's container;
here they acted as the developer, beside their SSH keys and their own Weft token, and some names speak to a program
before the app starts: `NODE_OPTIONS` and `BASH_ENV` name code for it to load, and `npm_config_registry` where to fetch
it. An agent's token held to one project's previews may set them (decision 0030), which is no say over a member's own
machine.

- **What steers the programs that start an app is left out, and named.** `weft_domain::LocalEnv` keeps back the names
  the common shells, runtimes, package managers and build tools document that they read for themselves
  (`crates/domain/src/local_env.rs`), where the machine looks names up (`LOCALDOMAIN`, `RES_OPTIONS`) and where programs
  keep files (`TMPDIR`) among them; the app gets every other variable. `weft dev` prints which it left out, that
  `weft env pull` reads them, and `--allow-env NAME`, which gives the app one on purpose. A name set in the person's
  own shell is theirs, as before. `ENV`, `TMP` and `TEMP` are left out where they name a path and given where they are a
  word (`ENV=preview`, `TEMP=0.7`). The list is of programs' names, so a new program's new name is let in until it is
  added: a list of names to let in would leave out most apps' own.
- **A dev command the project's settings name is asked about once.** The checkout's own command is the code the person
  is about to run anyway. The settings' one (decision 0098), used where the checkout names none, can be changed from
  anywhere by whoever may change the project, so it is refused, shown in full, until `weft dev --accept-command`. That
  command is remembered for that project on that control plane, in `dev-commands.json` beside the person's token,
  until it changes.
