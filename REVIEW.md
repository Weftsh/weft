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
- **Sealed-row metadata (#83):** `update()` on a row that holds sealed ciphertext must not write
  `sealed_secret` / `created_at` (so concurrent `reseal` / secret rotation / `WEFT_SECRET_KEY` rotation
  cannot be clobbered). Enforced for `SealedValues` via `reseal` compare-and-set; apply the same rule to
  any store `update()` that shares a row with sealed bytes (e.g. webhooks).
- **Host-file collector unknowns (#80):** keep `Unknown` reachable when every probe misses (do not count
  always-present defaults as “known”). Prefer Weft lockdown files over conflicting Ubuntu defaults in
  tests (`hygiene_collect_tests`); OpenSSH `*.conf` first-match-wins is held there too.
- **Marketing / landing copy readiness:** never merge marketing or landing copy ahead of its backing
  feature PR. (`Available` templates requiring a `RuntimeSpec` is gated in domain tests; the copy-ahead
  rule is still a review call.)

## Design review

A verdict of its own, beside the code's, on every new page or screen and every change to how one looks or reads
(`CLAUDE.md`, "From a feature to main", step 9). It needs screenshots at 1280px and 375px, the homepage's beside them,
and passes only when each of these does:

- **It could only be Weft's.** Read every heading, paragraph and card as if another company's name were on it. One that is
  still true says nothing: replace it with what only Weft knows (a real command and what it printed, a number we
  measured, a screen of the product as it is), or take it out.
- **The page has the shape of what it says.** No section is there because pages have one: a hero, three equal cards with
  an icon each, a row of claims, a FAQ and a closing call to action is a template until each part has earned its place.
  One idea to a section, and the one thing to do is plain at first sight.
- **It is made of the site's own parts.** The type, spacing, colour, motion and drawings of the homepage, from the tokens
  in `web/site/src/styles`, not a poorer copy beside them.
- **The words are plain and hold up.** No filler, no three adjectives in a row, no "not just X, but Y", nothing the product
  does not do today; what is not built yet is said to be, where it is read first.
- **It is as good on a phone**, and next to the homepage neither looks like it came from somewhere else.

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
- Whose request it is is decided once, where it comes in (`visitors.rs`), and handed across an in-process hop as a
  `Visitor`, never as a header anyone may send (`xtask` `mcp_hop`, and ast-grep's `visitor-address-from-header`);
  MCP/API tests must not use disjunctive `contains(error_code) || …` (`xtask` `mcp_hop`). String-typed keyless MCP
  args reject JSON numbers (`weft-contracts` `keyless_mcp` tests).
- Hygiene host probes are rooted at `collect_from(root, …)` with no absolute `/etc/…` literals
  (`xtask` `hygiene_root`); Available marketplace templates require a `RuntimeSpec`
  (`weft-domain` marketplace tests).
- Postgres `MIGRATIONS` versions must match each `include_str!` filename prefix and stay sequential `1..=N`
  (`xtask` `migrations` registry; PR #106 Blocker: a renumbered file left at a stale version permanently skips
  intermediates because `migrate()` filters `*v > applied`).
- Any new `xtask` static gate that parses code/SQL/config must ship adversarial parser-boundary unit tests:
  comments with unmatched quotes, char literals `'"'` / `b'"'`, trailing clauses (`RETURNING` / `ORDER BY` /
  `LIMIT`), earliest-match clause ordering, and optional SQL keywords (`IF NOT EXISTS` / `IF EXISTS`).
