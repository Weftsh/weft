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

## How a pull request is reviewed

On GitHub, on every pull request, before it merges: the review there is waited for unless the maintainer directly says
otherwise. An agent of the author's own may read it first, by the same rules, and does not stand in for it (both said 22
December 2026).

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
- Its `Walk:` lines name steps that try what its `Changelog:` lines say, and a `Not walked:` is a reason (decision 0237).
- It changes nothing itself: not the branch, not GitHub.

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
(`docs/working/flow.md`, step 9). It needs screenshots at 1280px and 375px, the homepage's beside them,
and passes only when each of these does:

- **It could only be Weft's.** Read every heading, paragraph and card as if another company's name were on it. One that is
  still true says nothing: replace it with what only Weft knows (a real command and what it printed, a number we
  measured, a screen of the product as it is), or take it out.
- **The page has the shape of what it says.** No section is there because pages have one: a hero, three equal cards with
  an icon each, a row of claims, a FAQ and a closing call to action is a template until each part has earned its place.
  One idea to a section, and the one thing to do is plain at first sight.
- **It is made of the site's own parts.** The type, spacing, colour, motion and drawings of the homepage, from the tokens
  in `web/site/src/styles`, not a poorer copy beside them.
- **A list is read, not scrolled.** What is true of every row is said once, over the list: a badge on each that says the
  same is noise, and so is a button on each that leads to the same place. A row with one short line to say takes one
  line. Look at the whole page at once, at both widths: if it is one block repeated, it needs a shape.
- **The words are plain and hold up.** No filler, no three adjectives in a row, no "not just X, but Y", nothing the product
  does not do today; what is not built yet is said to be, where it is read first.
- **It is as good on a phone**, and next to the homepage neither looks like it came from somewhere else.

**The pull request says whether the skill `frontend-design:frontend-design` was loaded**, in its template's line, beside the
pictures at 1280px and 375px. A changed screen with no such line, or with "no screen changed", is a finding. "The skill was
not available here" is not one.

**Then the screen is critiqued from the side of the person who uses it.** For every new or changed screen the reviewer loads
the skill `design:design-critique` and goes through its five parts: first impression, usability, hierarchy, consistency,
accessibility. A reviewer that cannot load it says so and goes through the five all the same. The rules above win where they
differ. It is a few lines in the review's comment:

- **Critical, which blocks:** a person cannot finish what the screen is for, is told something wrong, may do harm without a
  warning, cannot read a text (contrast under 4.5:1, large text 3:1), or cannot reach or name a control by keyboard, screen
  reader or thumb (under 24 by 24 pixels; links inside a sentence aside).
- **Anything smaller is a suggestion** and never holds up a merge. Taste is not a finding.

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
- Whose request it is is decided once, where it comes in (`visitors.rs`), and handed across an in-process hop as a
  `Visitor`, never as a header anyone may send (`xtask` `mcp_hop`, and ast-grep's `visitor-address-from-header`);
  MCP/API tests must not use disjunctive `contains(error_code) || …` (`xtask` `mcp_hop`). String-typed keyless MCP
  args reject JSON numbers (`weft-contracts` `keyless_mcp` tests).
- Hygiene host probes are rooted at `collect_from(root, …)` with no absolute `/etc/…` literals
  (`xtask` `hygiene_root`); Available marketplace templates require a `RuntimeSpec`
  (`weft-domain` marketplace tests).
- Sealed-row metadata (#83): an `UPDATE` that writes a sealed column writes nothing of the row that is not about the
  secret (`xtask/src/security/sealed_sql.rs`), and what a store changes of a row leaves what was sealed again
  (`a_metadata_update_keeps_a_resealed_ciphertext`, for each kind with `HAS_METADATA_UPDATE`).
- Long names in `Confirm` and `Command` (#83, #150, #154): every step that opens a dialog holds its words and buttons
  inside it (`onScreen` in `tests/steps/confirm.ts`), by each button's own edges, as what runs out on the left adds
  nothing to `scrollWidth`.
- Any new `xtask` static gate that parses code/SQL/config must ship adversarial parser-boundary unit tests:
  comments with unmatched quotes, char literals `'"'` / `b'"'`, trailing clauses (`RETURNING` / `ORDER BY` /
  `LIMIT`), earliest-match clause ordering, and optional SQL keywords (`IF NOT EXISTS` / `IF EXISTS`). One that reads
  Rust through a reader of `scan.rs` gets the Rust ones from `at_the_edges`, which `cargo xtask check` asks for
  (`hard_cases`); one that reads Rust in another way (`without_tests`, by line) calls it by itself.
  One that reads a script for a call or an object gets its layouts from `in_every_layout`, which `cargo xtask check` asks
  for too.
- Fenced `sh`/`bash` in `docs/e2e/*.md` that asks `host` must load `tools/e2e/env.sh` first, or mark
  `# weft-env: …` (`xtask` `e2e_env`; #1573 / #1581).
