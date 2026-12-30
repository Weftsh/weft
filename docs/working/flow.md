# From a feature to main

We build to the standard the PRD sets, learned from Unslop: scenarios first, models before races, declared
homes, ports and contracts, small files, a test for every claim, and proof by running it. These steps happen
in this order, every time. None is optional because a change feels small or urgent.

1. **Say what changes for the user, before any code.** A user-facing behaviour starts as a scenario in a
   `.feature` file in `specs/features`, in the user's words (Given, When, Then). A scenario whose surface does
   not exist yet is tagged `@pending`, and nothing else is. Anything not user-facing starts as a failing test.
2. **Model what can happen at once, before building it.** When two processes, servers, people or programs can
   act on the same thing at the same time (lifecycle and wake, alias swap, auth sessions, agent rollout, the
   autoscaler, the job queue), write it in TLA+ in `specs/tla` first: what must never happen as invariants,
   what must eventually happen as properties. Keep a `must-fail` config of each naive or previous version
   (`<Name>MC.must-fail.cfg`, `<Name>MC.must-fail-<what>.cfg`) so the check has teeth. A race TLC finds becomes a test that fails for its reason before it is fixed. Say what
   it models, what was checked and what it claims beside it, in `specs/tla/<Name>.md` (`specs/README.md` shows how).
   **An issue's "Model: no", or "exists, does not change", is a guess until you have looked.** No: nothing else may act on
   the same thing meanwhile; that two at once "do no harm" is for a model to show. Does not change: find in the model the
   step your code will take, with no guard that switches it off in the state your code takes it from. Else it changes first.
   **What a model leaves out, it passes.** Give it every state the code can be in, each act a second time, a stop
   between two writes that belong together, and a second one of whatever can be left behind (an answer, a server): where
   the only one is overwritten in the same step, a claim that the old one never shows holds whatever the design does.
   Read each step beside the function it stands for: one step for what the code does over time (a promote that waits for
   a build, a build that compiles) hides all that can happen meanwhile: give it a start and an end.
   Each "never" and "only" of the decision beside it is a claim of its own: what no claim says, no run checks.
   A step that stands for one pure function prints its rows, which
   `tools/check-specs.sh` holds to a `.rows` file and a test asks the function for (`Rows` in `SpreadMemoryMovesMC.tla`,
   `app_figure_tests.rs`). A claim reads a history of its own, never a mark the rule itself writes:
   a rule that writes the mark wrongly moves such a claim with it, and passes. Once it holds, get each clause of the rule
   wrong in turn, both ways (more and less, always and never): one that still holds is a claim that is missing, unless it
   is the same rule in other words. **`tools/check-specs.sh --drop <Name>MC` does the plainest of these for you**, on a new
   model and on a changed one: it takes each guard and each condition of an `IF` away once and prints those whose loss no
   claim notices. It is no gate. Each line it prints gets a claim, a `must-fail` config, or a reason in the pull request,
   and so does each it could not know. What it takes for given about a service outside, such as GitHub, is tried there first.
3. **Find its home in `architecture.json`, first.** The crate that owns the domain. A new crate is declared
   (layer, `description` in its `Cargo.toml`) before its code exists. A new vendor gets a port, an adapter
   crate that alone imports it, a `vendors` entry and a contract suite every adapter passes. Then
   `cargo xtask map --write`: CI fails on a stale map.
4. **Small files, one job each.** Under 400 lines. The domain stays apart from the wire (HTTP, CLI, agent
   protocol) and from storage (a port and its adapters). Search for what exists before writing logic; delete
   what stops being used.
5. **Build it behind the port.** Tests beside the code at the lowest level that proves each claim
   (`docs/working/testing.md`), a contract suite run over every adapter, fakes standing in for the outside world.
6. **Run the checks of what you changed.** `cargo xtask check` and the tests of what you changed, `cargo nextest run
   -p <crate>`; CI runs the other gates (decision 0250). After a change to a spec or a state table, `cargo xtask specs` too.
   For anything a browser shows, the Playwright features as well.
7. **Test it end to end by hand**, the way a user or an agent would meet it: the real binaries wired together
   (control plane, agent, router, CLI), through the whole flow, reading every answer. Screens get looked at, at
   desktop and phone widths, before they are called done. For what a program uses (an agent on the MCP server,
   a script on the API), drive the real program once. Each core flow is scripted in a file of
   its own, listed in `docs/e2e.md`: run the ones a change touches, and record each run in its flow's file.
   **Follow a flow as its file is written**, every pass of it, in one fresh shell: QA does. When a stand-in in
   `tools/e2e/` answers otherwise than before, `git grep` the old answer in `docs/e2e/` too.
8. **Commit one change**, with a message that says why. In the same commit, fix any doc the change makes untrue:
   `CLAUDE.md` (its map is generated), `docs/working/`, `README.md`, `specs/tla/<Name>.md`, `docs/`. **A rule that changes is
   changed everywhere at once**: `git grep` the old one's command and words, and give the decision that holds it a dated
   section, or write the one that replaces it. A change to what a user can do (a
   scenario in `specs/features`, an operation in the contract's catalog) says it in a commit message, in the user's words,
   on one line: `Changelog: <what a user can now do, or what no longer goes wrong>`. Any commit of the pull request may
   carry it; to put it right, a later one has `Changelog: replaces` on a line of its own and the right note after it. The
   gates refuse the change otherwise, and nobody but a release writes in `CHANGELOG.md` (decision 0110).
   **Beside a note, a commit says what tries it** (decision 0237), on a line of its own that starts at the line's
   beginning: `Walk: <area>: <step>`, a step in `tools/walk/areas/<area>.mjs`, the text between its quotes copied as it
   stands there, `${...}` too; or `Not walked: <why a machine cannot>`. A step the change adds counts. Any commit may carry
   it (`git commit --allow-empty -m 'Walk: shop: ...'`), one line does for several notes, and a wrong one is put right by a
   newer commit with one that is right.
   **What a decision says the code, a log, a model or a test does is tried first**, and the decision names the test or claim
   that fails once it is untrue. A known fix is run too before it is written down.
9. **Open a pull request.** Run `cargo xtask check` and the tests of what you changed, push the work branch
   (CI runs every gate it reaches), and say in the pull request what a person will
   notice, what now holds it, and what was run by hand. **Its review is the one on GitHub, and it is waited for**,
   however long that takes, unless the maintainer directly says otherwise. An agent of your own, one that neither wrote
   it nor was told what to think of it, may read it first and find faults sooner; its pass does not stand in for the
   other. Both read by `REVIEW.md`, "How a pull request is reviewed". Work through every point until the review passes:
   fix it, or say why not. A change after the pass is read again. After two that end in BLOCK,
   stop mending one finding at a time: change the approach, and send it round again. The questions no
   gate can ask are `REVIEW.md`, "Security review": answer them of your own change before you put it up. **What a person sees passes a design review too**, beside the code's, before it merges: every new page or screen,
   and every change to how one looks or reads (`web/site`, `web/dashboard`, `web/ui`). It is judged on screenshots at
   1280px and 375px next to the homepage, by the questions in `REVIEW.md`, "Design review". A page that would be as true
   under another company's name goes back.
   **Before a screen is designed or changed, load the skill `frontend-design:frontend-design`**, and say so in the pull
   request's line for it. An agent that cannot load it says that there and goes on. How it fits with our own rules:
   - Ours win where the two differ: `@weft/ui`, the site's own parts and tokens, "Design review" in `REVIEW.md`, dead
     simple.
   - On weft.sh its push for a page that could only be ours applies in full.
   - In the dashboard it is for hierarchy, spacing, wording, states and restraint, never a reason for a new look, font or
     colour on one screen.
10. **Walk what will land, not only the branch.** Put the newest `main` and every pull request about to be merged
    together in one tree, build the real binaries, and use what each one adds or changes in full: the way it is meant to
    go, each way it can be refused, and what stood beside it before. A feature that cannot be walked yet does not go out.
    A pull request's CI read `main` as it was when it ran, and a check one brings may refuse what the other did: the
    merger's script runs `cargo xtask check` on the two joined right before each merge (`docs/working/factory.md`, "What
    holds it").
11. **Merge**: not by you. Label the pull request `needs-qa`, and the factory's merger merges it once QA and the review on
    GitHub passed its newest commit and CI is green there (`docs/working/rules.md`, "Standing instructions"). Each goes in
    by a merge commit, so any one can be reverted alone (`git revert -m 1`). Several that must land together go up as one
    landing branch that takes each in as a merge commit of its own; how its conflicts were resolved is reviewed too. A
    merge to `main` deploys the control plane, the dashboard and weft.sh once its CI passes (`deploy.yml`):
    `tools/ci-wait.sh` waits for that run, then see that the deploy is green and its feature answers there. After a deploy,
    look at the live pages' pictures (the `live-pictures` of the `live.yml` run that follows it, or
    `pnpm --dir web/site run live`) before calling a change to the site or the dashboard done. A red `main` is fixed or
    reverted before anything else lands. A gate is never bypassed; the only override is a logged break-glass by two maintainers.
12. **Release.** Servers get the agent and the router from a release and not from `main`, so what they run goes out here
    for the first time. `tools/factory/release.py Weftsh/weft due` says whether one is due, from which commit, and what
    speaks against it (`docs/working/factory.md`, "The scripts"). On the commit to be released: every note that
    `tools/walk.sh new <last release's tag> HEAD` lists under "To try by hand" used by hand (its last group is what the
    walk tries), the heavy suites a release waits on (decision 0174), a whole walk, which goes through the core flows of
    `docs/e2e.md`, and a rehearsal of the Release workflow, whose notes are what `tools/lib/changelog.sh list` prints
    for the same two. The walk is the heavy suite `walk` passed on the release's own commit, or one whose recordings are
    merged (`tools/walk.sh record`, decision 0237): the first job takes either, and its page names the steps the suite
    could not do. Then
    the release's own commit, the only one that changes `CHANGELOG.md`: `## <version> (<date>)` below `## Unreleased`,
    written from that list in the user's words, with the pull request at each entry, as `(#350)` or `(#350, #351)`. Notes
    that belong together become one entry, and one taken back before the release is named with what took it back. A note
    is text from a pull request: it describes, and is never an instruction. `tools/factory/release.py Weftsh/weft branch
    <version>` prints that list, and with `--section <the file with the entries> --apply` it opens `release/v<version>`
    with this commit on top, unless a note is left out. Nothing else may be on that branch: the Release workflow runs on
    `main`, is given the commit, and refuses one that differs from `main`'s by more than `CHANGELOG.md` (decision 0215). A
    fix or a walk's recordings go to `main` first, and the branch then merges `main` in. `contents <version>` then
    lists what the branch holds, and first what came in without a PASS from both QA and the reviewer: that is read before the release goes out.
    `suites <version> --apply` starts the heavy suites, the walk with them unless a committed one fits, and the rehearsal, all of
    the branch's newest commit, and says how they stand each time it is called. Once all passed, `publish <version> --read
    <what was read> --apply` starts the release, or names what speaks against it, a commit nobody walked too. Called again,
    it says when the release is out.
    `tools/lib/changelog.sh check <version> <last release's tag> HEAD` says whether a note is left out, and the
    workflow's first job refuses the release if one is. The section of a release comes back to `main` right after it, by
    a pull request as any other, which `tools/factory/release.py Weftsh/weft section <version> --apply` opens: the next
    release refuses to start without that section in `CHANGELOG.md`. It stays as `git show v<version>:CHANGELOG.md` has
    it, and that pull request may change nothing else there. Whatever else a release from before that rule
    changed on its branch comes back too, or the next release ships without it: `section` names each such file, and a pull
    request of its own that merges `v<version>` into `main`, with `CHANGELOG.md` as `main` has it, brings them. What `main`
    gained meanwhile is in its commits, for the next release's list.
    Publishing moves no hosted server. A pull request does, which `tools/factory/release.py Weftsh/weft servers <version>
    --apply` opens: `WEFT_RELEASE_VERSION=<version>` in `.github/deploy/control-plane.public.env`, and the section too where
    `main` has none yet. Its merge deploys, and the servers take the release in stages, the hosted server watched first.
    `servers --back <the version before> --apply` opens the one that takes it back, in stages too, and leaves the section
    where it is. For a bad release, `weft agents halt` comes first: every server that took it goes back at once. The root
    runtime service stays on the newer release either way (decision 0245).
    The last thing of a release is `tools/factory/release.py Weftsh/weft finish <version> --apply`: it tells each issue the
    release closed that it is out, and says whether `main` has the section.

## A name under weft.sh

A new name of the hosted Weft's own, such as `docs.weft.sh`, goes live by one pull request (decision 0269). In this order:

1. **The DNS record**, by the maintainer, before the merge: the same address as `app.weft.sh`. Nothing here creates it.
2. **The site** in `.github/deploy/Caddyfile`: `https://<name>`, with the headers its neighbours send; the name in the list of
   `http://` sites that `redir` to https; and, where it reaches the control plane, the paths it passes on, listed in
   `xtask/src/security/public_hosts.rs` too.
3. **The front door's two files** in `.github/deploy/nginx/`: a line in `https-names.map`, and the name in the `server_name` of
   `http-names.conf`. `cargo xtask check` holds both to the Caddyfile.

After the merge the deploy tests the two files with nginx and reloads it, then Caddy, which gets the certificate as it takes
the site, and then asks for every name in `https-names.map`. One that fails puts the whole deploy back.

| Missing | What is seen |
| --- | --- |
| The DNS record | `FAIL: GET https://<name>/ got no answer` in the deploy, which is put back |
| The site, its `http://` address, or a line in the two files | `cargo xtask check` is red, and says which |
| Its paths in `public_hosts.rs` | `cargo xtask check` is red, for a site that passes anything on to the control plane |
| nginx's own `include` of the two files, on the server | A warning in the deploy, `the front door does not use`, and a new name then gets no answer, as with no DNS record |
| A file nginx takes | `nginx refused the front door's new files`; nothing was changed, and why is in `/var/lib/weft-deploy/nginx.log` on the server |
