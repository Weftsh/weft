# 0127: The pnpm workspace held to architecture.json

Date: 2026-12-08. Status: accepted.

## Question

The PRD's architecture says boundaries are enforced by machines: "`architecture.json` declares layers and allowed
dependencies; CI fails on violations", for the Rust crates through `cargo metadata` and for the web packages through
"the pnpm graph". The crates were held to it from the first commit; the five packages in `web/pnpm-workspace.yaml`
(the marketing site, the API's TypeScript SDK, the dashboard's controls, the dashboard, and `@weftsh/app`) were held to
nothing but their own builds. Nothing stopped the dashboard from reaching into `web/ui/src` by a relative path, the
SDK from depending on the dashboard, or a package from importing something its package.json never declared and the
lockfile therefore never pinned. How is the web side held to the same file?

## Decision

- **architecture.json gains a `packages` section**: each workspace package by its package.json name, with its
  folder (`path`), the workspace packages it may depend on (`mayUse`), and the files outside its folder it may
  import (`reads`). Today the dashboard may use `@weft/sdk` and `@weft/ui`; the marketing site reads `skills/weft/`
  and `docs/` (decision 0104); the rest use nothing of each other.
- **`cargo xtask check` holds the workspace to it** (`xtask/src/web_graph.rs`), reading files alone, with no Node
  or pnpm, so it runs in the pre-commit hook in well under a second:
  - every folder `web/pnpm-workspace.yaml` lists has an entry, and every entry is a folder it lists;
  - each package.json is named as its entry, and depends on no workspace package its entry does not name, however
    its version is written;
  - each import in a package's code (`.ts`, `.tsx`, `.mts`, `.cts`, `.js`, `.jsx`, `.mjs`, `.cjs`, `.astro`) names
    a workspace package its entry allows, a package its own package.json declares, the package itself, Node's own
    (`node:`), Astro's or Vite's virtual modules, or a file inside its own folder or one it `reads`. A relative
    import that leaves the folder for anywhere else is refused, as is one that climbs out of the repository.
- **Imports are read line by line, not parsed.** An `import` or `export` statement (or the `} from "x"` that ends
  one) names its module with `from` or a bare `import "x"`; `import("x")` and `require("x")` name one anywhere. A
  sentence in a string that says `from "/"` is no import. A template with `${}` is not read, so a dynamic import
  built at run time is not checked: none exists today.

## Consequences

- A new dependency between web packages, or a file read from outside a package, is a change to architecture.json in
  the same commit, as a new dependency between crates is.
- The check found nothing to fix on the tree as it stood. Narrowing the dashboard's `mayUse` to `@weft/sdk` alone
  makes `cargo xtask check` fail with 62 findings: its dependency on `@weft/ui` and every file that imports it.
- ESLint and Prettier, the other web gates the PRD names, come in commits of their own: they bring packages into the
  lockfile, and Prettier's first run rewrites files.
