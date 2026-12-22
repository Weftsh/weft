# PR review invariants

Findings from review that are not (yet) fully enforced by green `main` feature code.
Deterministic gates live in `xtask` where possible; the rest are checked by hand in review.
Keep this file short.

## Host-file collectors (#80)

- Parameterize collectors by root path (`collect_from(root, …)`); never read only live `/etc`.
- Test against materialized `lockdown.rs` files (`00-weft.conf`, `52weft-upgrades`, `/etc/weft/firewall.nft`)
  beside conflicting Ubuntu defaults (`50-cloud-init.conf`, `ufw.conf` with `ENABLED=no`, `20auto-upgrades` `"0"`).
- Honor OpenSSH sorted `*.conf` first-match-wins precedence (`sshd_config.d` before `sshd_config`).
- Keep `Unknown` reachable when every probe misses (do not count always-present defaults as “known”).

## In-process `Router::oneshot` and MCP HTTP (#78)

- Forward `x-forwarded-for` / `x-real-ip` (and `user-agent` when needed) across internal `Router::oneshot` hops.
- Test two distinct client IPs for independent rate-limit buckets (never collapse to a shared `"unknown"`).
- Never heuristically coerce string arguments to JSON numbers.
- Preserve OAuth 2.1 `401` discovery (decision 0161) on unauthenticated MCP `initialize` / connect.
- Assert on parsed error codes (e.g. `(rate_limited)` / `(invalid_input)`) rather than over-broad disjunctive
  `contains(...) || ...` checks that can pass against `(internal)` fallback text when bridging internal HTTP
  handlers.

## Environment scoping, feature readiness, webhooks (#81–#83)

- Scope `env.unset` / env mutations to the target environment(s) actually removed or changed.
- Never mark an unimplemented template `Available`, or merge marketing/landing copy, ahead of its backing feature PR.
- Check HTTP `2xx` status before failing webhook delivery on response body size limits (`LengthLimitError`).
- Metadata `update()` on a row that holds sealed ciphertext must not write `sealed_secret` / `created_at`
  (so concurrent `reseal` / secret rotation / `WEFT_SECRET_KEY` rotation cannot be clobbered). Enforced for
  `SealedValues` via `reseal` compare-and-set today; apply the same rule to any store `update()` that shares a
  row with sealed bytes (e.g. webhooks).

## Static gates already on

- No committed `/opt/cursor/` paths (`xtask` `cursor_paths`).
- `UPDATE`/`DELETE` on team-column tables need a team predicate unless allowlisted (`xtask` `team_sql`).
- Marketing `web/site/src/content*.ts` quoted strings must not hold Markdown backticks (`xtask` `site_prose`);
  render semantic `<code>` in `.astro` instead (PR #88 Round 2). Site Playwright guardrails assert the same in
  rendered prose outside `pre`/`code`/`kbd`/`samp`.
- Postgres `MIGRATIONS` versions must match each `include_str!` filename prefix and stay sequential `1..=N`
  (`xtask` `migrations` registry; PR #106 Blocker: a renumbered file left at a stale version permanently skips
  intermediates because `migrate()` filters `*v > applied`).
- Any new `xtask` static gate that parses code/SQL/config must ship adversarial parser-boundary unit tests:
  comments with unmatched quotes, char literals `'"'` / `b'"'`, trailing clauses (`RETURNING` / `ORDER BY` /
  `LIMIT`), earliest-match clause ordering, and optional SQL keywords (`IF NOT EXISTS` / `IF EXISTS`).
