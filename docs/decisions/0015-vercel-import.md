# 0015: Importing a project from Vercel

Date: 2026-12-02. Status: accepted.

## Question

The PRD calls moving from Vercel the growth lever: "A Vercel importer takes a Vercel token, copies projects,
env vars and domains, and walks the DNS switch." weft.sh's Move from Vercel page promises it ("Paste a Vercel
token. We copy env vars and domains."). What is copied, what is not, and what happens to the token?

## Decision

- **Behind a port, `Importer`**, so another host's importer (Netlify, Render) is another adapter.
  `weft-adapter-vercel` reads Vercel's REST API: the project (its linked GitHub repository, root directory,
  framework and the build settings made on Vercel's dashboard), its environment variables (decrypted where
  Vercel allows) and its domains.
- **What is copied**: a Weft project with the same name (or one given), the same repository and root
  directory; each variable for production and previews as Vercel targets it; each custom domain.
- **What is named, never dropped silently**: variables Vercel keeps sensitive (it will not show their values:
  set them with `weft env set`), development-only variables, `*.vercel.app` domains, branch-only domains, and
  build settings made on Vercel's dashboard rather than in `vercel.json` (Weft reads `vercel.json`, so it
  says what to add there).
- **Importing into an existing project** of the same name adds to it: variables are set, domains added.
- **The token is used once and never kept**: it goes from the CLI (`VERCEL_TOKEN`, or typed in) to the
  control plane over the API and is dropped after the import. It never goes on a command line.
- **What is planned is pure** (`weft_application::plan_import`): from what was read, the project, variables,
  domains and warnings, tested without Vercel; the control plane carries the plan out through the same use
  cases `weft projects`, `weft env` and `weft domains` use.

## What this leaves for later

- Walking the DNS switch (it needs managed DNS and TLS), and listing a token's projects to pick from.
- Importing every project of a Vercel team at once.
