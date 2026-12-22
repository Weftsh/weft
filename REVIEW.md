# PR review invariants

Findings from review that are not (yet) fully enforced by green `main` feature code.
Deterministic gates live in `xtask` where possible; the rest are checked by hand in review.
Keep this file short. When a bullet gains a gate, delete the prose here and point at the gate in
"Static gates already on".

## Still judgment / in-flight feature code

- **Env scoping (#81):** scope `env.unset` / env mutations to the target environment(s) actually removed
  or changed — not every environment.
- **Webhook body limits (#83):** check HTTP `2xx` status before failing delivery on response body size
  limits (`LengthLimitError`). Lands with outbound webhooks.
- **Host-file collector unknowns (#80):** keep `Unknown` reachable when every probe misses (do not count
  always-present defaults as “known”). Prefer Weft lockdown files over conflicting Ubuntu defaults in
  tests (`hygiene_collect_tests`); OpenSSH `*.conf` first-match-wins is held there too.
- **Marketing / landing copy readiness:** never merge marketing or landing copy ahead of its backing
  feature PR. (`Available` templates requiring a `RuntimeSpec` is gated in domain tests; the copy-ahead
  rule is still a review call.)

## Static gates already on

- No committed `/opt/cursor/` paths (`xtask` `cursor_paths`).
- `UPDATE`/`DELETE` on team-column tables need a team predicate unless allowlisted (`xtask` `team_sql`).
- Marketing `web/site/src/content*.ts` quoted strings must not hold Markdown backticks (`xtask` `site_prose`);
  render semantic `<code>` in `.astro` instead (PR #88 Round 2). Site Playwright guardrails assert the same in
  rendered prose outside `pre`/`code`/`kbd`/`samp`.
- Site `<button>` tags need a design-system class (`xtask` `site_buttons`); dashboard raw controls via
  `xtask` `web_rules`; Playwright UA-face detection in `specs/features/*/guardrails.feature`.
- No `web/site/api/` or Netlify `_redirects` (`xtask` `tools_proxy`); SCHEMA_HINT ↔ REQUEST_SCHEMA_HINT
  (`xtask` `tools_schema`); `json-as-unwrap-or` (ast-grep).
- MCP keyless `oneshot` hops forward `x-forwarded-for` / `x-real-ip` / `user-agent`; MCP/API tests must
  not use disjunctive `contains(error_code) || …` (`xtask` `mcp_hop`). String-typed keyless MCP args reject
  JSON numbers (`weft-contracts` `keyless_mcp` tests).
- Hygiene host probes are rooted at `collect_from(root, …)` with no absolute `/etc/…` literals
  (`xtask` `hygiene_root`); Available marketplace templates require a `RuntimeSpec`
  (`weft-domain` marketplace tests).
- Postgres `MIGRATIONS` versions must match each `include_str!` filename prefix and stay sequential `1..=N`
  (`xtask` `migrations` registry; PR #106 Blocker: a renumbered file left at a stale version permanently skips
  intermediates because `migrate()` filters `*v > applied`).
- Sealed-row metadata (#83): a non-secret `UPDATE` must not write `sealed*` beside mutable metadata
  (`xtask` `sealed_sql`); `SealedValues` contract `a_metadata_update_keeps_a_resealed_ciphertext` for every
  kind with `HAS_METADATA_UPDATE` (webhooks `update`, cloud `set_scaling` / limit / size).
- Confirm / Command long URLs (#83 / #150): `wrap-anywhere` + `grid-cols-[minmax(0,1fr)]` (not `break-words`
  alone — Grid `auto` tracks ignore `overflow-wrap: break-word`); Playwright guardrails assert
  `scrollWidth <= clientWidth` on the page and on `alertdialog` / Command at 375px with a long unbroken
  webhook URL (`…/wh_0123…XYZ`).
- Any new `xtask` static gate that parses code/SQL/config must ship adversarial parser-boundary unit tests:
  comments with unmatched quotes, char literals `'"'` / `b'"'`, trailing clauses (`RETURNING` / `ORDER BY` /
  `LIMIT`), earliest-match clause ordering, and optional SQL keywords (`IF NOT EXISTS` / `IF EXISTS`).
