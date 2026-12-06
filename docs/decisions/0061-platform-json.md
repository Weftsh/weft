# 0061: platform.json, Weft's own deploy file

Status: accepted, 4 December 2026.

## The question

The PRD names `platform.json` four times: first in the config precedence (`platform.json` → `vercel.json` → Procfile →
Dockerfile → framework detection), as "optional", "schema-validated; secrets only via env", the declarative project
file that "covers GitOps", and with "a Procfile-style section". The domain already ranked it first
(`ConfigKind::Platform`), but nothing read it, so a repository could not say anything to Weft that vercel.json and a
Procfile could not say between them, and could not say both in one file.

## What it is

`platform.json` is **vercel.json's keys that Weft applies, said the same way, and a Procfile's processes as
`processes`**:

```json
{
  "$schema": "https://weft.sh/schema/platform.json",
  "buildCommand": "pnpm build",
  "outputDirectory": "dist",
  "processes": { "web": "node server.js", "worker": "node worker.js", "release": "node migrate.js" },
  "rewrites": [{ "source": "/((?!api/).*)", "destination": "/index.html" }],
  "crons": [{ "path": "/api/nightly", "schedule": "0 3 * * *" }]
}
```

- **Nothing new to learn.** Every key but `processes` is a vercel.json key, read by the same code with the same
  rules (`weft-adapter-config-vercel`, which reads both). Moving is renaming vercel.json and dropping what its
  warnings named. `processes` follows the Procfile's rules exactly, which now live in the domain
  (`DeploySpec::add_process`) so the two files cannot drift: `web` takes HTTP, `release` runs before a revision
  takes traffic and a failure stops the release, and every other name is a worker; names are letters, digits,
  `_` or `-`, each once.
- **Every key is checked.** vercel.json is someone else's format, so a key Weft does not apply is a warning and the
  deploy goes on. platform.json is ours, so a key it does not know is a mistake: the deploy stops, naming the key's
  path (`redirects[0].permanant is not a platform.json key`). That includes vercel.json keys Weft ignores
  (`regions`, `functions.*.memory`): in our own file they would only mislead.
- **The schema is one file**, `skills/weft/platform.schema.json` (JSON Schema 2020-12, the subset editors and the
  adapter both read). The adapter checks every document against it before reading it, so the schema an editor
  completes from and the rules a deploy is held to are the same file; a test refuses a schema keyword the checker
  does not know, so the file cannot promise what is not checked. weft.sh serves it at `/schema/platform.json`,
  which `$schema` names, and the agent skill sits beside it.
- **Secrets only through the environment.** `env` and `build.env` are committed in plain text, as in vercel.json.
  A name that says it is a secret (one holding `TOKEN`, `SECRET`, `PASSWORD`, `PRIVATE` or `CREDENTIAL`, or
  ending `_KEY`) gets a warning that says to set it with `weft env set` instead and to replace it if it was real.
  Names a framework makes public on purpose (`NEXT_PUBLIC_`, `VITE_`, `PUBLIC_`) are left alone. A warning, not
  a refusal, because the name alone cannot tell a publishable key from a secret one.
- **Precedence is unchanged**: platform.json first, and a vercel.json or Procfile beside it is named in a warning as
  not used, as every lower-precedence file already is. A build's `.vercel/output` still decides what is served.

## What it leaves out

- **Project settings** (freeze, firewall, access policy, domains). The PRD's "covers GitOps" could mean them too.
  They stay in the API, where the dashboard, CLI and MCP change them and each change is in the activity log; a file
  in the repository would be a second place to set the same thing, and which wins when they disagree is a question
  for the maintainer. Scripted with `weft --json`, they are reviewable today.
- **Cron jobs that run a command** in a one-off container: crons stay requests to the running app (decision 0012). Decision 0095 has since added them, as `command` in place of `path`.
- **A Dockerfile** has its rank in the precedence but no reader yet.
