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

## How a pull request is reviewed

By a separate agent, on every pull request, before it merges (said 22 December 2026):

- It is given the pull request, its tree and this file, and not the author's opinion: the description is a claim to check.
- It reads the whole change and the code around it, in this order: does each fix close its hole on every path, and open
  no other; what an honest user loses, on an upgrade and a rollback too; races, crashes between two steps and error
  paths; whether each new test fails without the change, and none was made weaker; whether each rule catches its fault
  and lets innocent code by; whether what is written is true.
- A finding counts only with proof: a failing case walked through the code, or the exact lines. It is a **blocker** (wrong,
  unsafe or untrue in a way that matters to someone), a **should** or a **nit**. PASS means no blocker is left. It says what
  it did not check.
- The author checks each finding against the code, fixes what is real starting with a test that fails for it, and answers
  what is not. What changed after the verdict is read again, by the same rules.
- It changes nothing itself: not the branch, not GitHub. The author copies its verdict into the description as it was
  given.

A verdict is written like this, in plain text (a code block or a quotation is taken for an example), with the whole id of
the commit it read, and signed on its last line by somebody the description's `Built by:` does not name:

```
VERDICT: PASS
Commit 0f0e0d0c0b0a0f0e0d0c0b0a0f0e0d0c0b0a0f0e
Not checked: the upgrade suite
— Ada, reviewer
```

It is `BLOCK` while a blocker is left. A review of a screen (below) is a `DESIGN VERDICT:` and names the widths it looked at,
1280px and 375px, or says `No screen:` and why. Whoever walked the change by hand (`CLAUDE.md`, step 10) leaves a
`TEST VERDICT:` with `End to end:` and what they ran. `Needs human check:` and a reason asks for the maintainer, who is also
asked about a change by somebody who may not push here and about one to the gate itself.

The `agent-gate` status reads them all, from the description and from comments by anybody who may push here, and says what a
pull request still lacks (decision 0225). A comment with a verdict starts it. After the description changed, or `main` was
merged in, start it by hand:

```sh
gh api -X POST repos/Weftsh/weft/actions/workflows/agent-gate.yml/dispatches -f ref=main -f 'inputs[pr]=<number>'
```

## Security review: what no gate can tell

A gate finds a shape. Whether the shape is right is read, on every change that takes in something from outside, keeps
something, or hands something out. For each, the change says the answer or shows the test that tries the attack:

- **Who chose this value, and what is the most it can be?** A length, a count, a time, a name, a pattern: each is some
  caller's until it is checked. Past the most, the change says what happens, to that caller alone.
- **A name is not an owner.** An id, a host or an address someone sends is looked up among what is theirs, never among
  everything and then compared. An answer about what is not theirs is the one for what is not there.
- **One party never decides for the rest.** What one server, app, visitor or team says moves that one alone: not another
  team's app, not a rollout, not a timer or a certificate shared by all.
- **An operator's credential is never spent on something a team only names**: a repository, a bucket, an address, a
  record. It is spent on what the team was shown to hold.
- **What outlives the check is checked again.** A socket, a stream, a held request, a job, a kept copy: when the member is
  removed, the token revoked, the project taken down or deleted, what is already open ends too, and the change says how
  soon.
- **It is read under the lock it is written under.** A plan, a limit or a standing read first and acted on later is
  judged again as it is written (`specs/tla` first, for more than one writer).
- **Waiting on someone else has its own limit**, in time and in number, so a slow vendor, bucket or app holds up its own
  team and nobody else.
- **What is kept says where it goes.** A map, a table or a folder that grows by what callers send names what takes an entry
  out; a table with a stated lifetime has a sweep, and deleting a project says what of it stays.
- **A folder someone else wrote is not ours to walk by path.** A repository, a build or an app may change it while it is
  read.
- **A credential goes only to the origin it is for**, across redirects, and never into a log, an address or what an app
  can read. A refusal says why without saying what else is there.
- **Both ends may be a release apart.** An agent, a router, a CLI or a control plane of the release before meets this one:
  what it does not know it says, and what it cannot read it does not take for nothing.
- **A failure is said to the person it stops**, where they look, in words that say what to do. A check that could not be
  made is not a check that passed.
- **What must be told of is written in one step with its entry**, so neither is ever there alone; and what a refusal undoes
  was one step too.
- **What a vendor is asked to make or pay is written down before it is asked**, and looked for there before it is asked
  again, however long after.
- **"Cannot tell" never lets more people in, nor stands in for the bad answer.** A check that can put a deploy back, stop an
  app or remove a server tells a wrong answer from none.
- **A signature says who wrote a thing, not who may read it.** What is kept where others read says what is in it.
- **Ask the real program before writing a parser for what it reads**, and keep its answers as the test's cases.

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

- Each file in `xtask/src/security/` and each rule in `.unslop/ast-grep/rules/` and `.semgrep/` says at its head what it
  refuses and which hole it was made for. A hole found in review gets one there, or, where none can tell, a line above.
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
- Any new `xtask` static gate that parses code/SQL/config must ship adversarial parser-boundary unit tests:
  comments with unmatched quotes, char literals `'"'` / `b'"'`, trailing clauses (`RETURNING` / `ORDER BY` /
  `LIMIT`), earliest-match clause ordering, and optional SQL keywords (`IF NOT EXISTS` / `IF EXISTS`).
