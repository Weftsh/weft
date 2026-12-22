# 0238: MCP's newest revision is served beside the ones before it, and keeps nothing for a client

Date: 2026-12-22. Status: accepted.

## Question

MCP's revision 2026-07-28 drops the handshake. Each request says by itself which version it speaks and what its client
can do; a server may ask the client's person something before it answers, may hand out a task for work that takes a
while, may offer pages a chat shows (MCP Apps) and playbooks an agent reads (skills). Weft served 2025-03-26 to
2025-11-25 (decisions 0161 and 0213), and clients that speak those are in use. How are both served from one address, and
what of the new is worth having here?

## Decision

- **One address, two ways of speaking.** `/v1/mcp`, `/v1/mcp/keyless` and `weft mcp` answer both.
  - A request is of the newest revision when its `MCP-Protocol-Version` header is `2026-07-28`, when its `_meta` names a
    version no older revision has, or when it is `server/discover`. Any other is of before, and is answered as it was
    before this decision, to the byte: no new field, no new method, nothing asked. That a client says in `initialize`
    that it can ask its person something changes nothing for it.
  - One of the newest is held to what the revision asks for: its version and its client's capabilities in `_meta`, and
    over HTTP the same version, method and name in its headers. What stands in front of a server may read the headers
    alone, so a header that names one tool beside a body that calls another is refused.
  - A version nobody serves is refused in the words of whoever asks: `-32022` with the versions served, or the message
    of before.
- **Everything that holds one holds the other.** Who may ask, whose page may, how large a message is, how often an
  address or a caller asks, what a token reaches, idempotency keys, the activity log: the newest revision's calls go
  through the same route and the same API in process, with the caller's own token
  (`bins/control-plane/src/http/mcp_calls.rs`).
- **A person is asked before a call that cannot be taken back**, where their client says it can ask (elicitation).
  - It is every tool marked `destructiveHint`, off the same field (`Does::for_good`), so the mark and the question never
    say two things. A dry run is not asked about.
  - The question says what the tool does and every input it was given, one to a line and whole, with what draws as
    nothing or turns text around written out, a long run of spaces counted, and a secret named but not shown. Nothing is
    cut: the part left out is where a command would hide what its person is not meant to read.
  - The yes is tied to that call. The question goes out with a `requestState`: a time, a word used once, and a MAC over
    the tool, the arguments, the team, the caller and the very token, under a key derived for this alone
    (`WEFT_SECRET_KEY`, "weft mcp request states v1"). It is good for ten minutes and once, on every control plane: its
    word is spent in the store idempotency keys are kept in, before the call is made. It says nothing of the call. An
    answer that fails any of that does nothing, and the person is asked again and told why.
  - **It is a courtesy, not a boundary.** The client passes on what its person said, so a client can say yes by itself,
    and one that cannot ask is not asked. What a token may do is still the token's to say (decision 0030): an agent that
    must not delete is given a token that cannot.
  - Where a cloud account is connected with no region or no most servers, the same form asks for them.
- **A secret is given on the dashboard, never in the chat.** Where a call leaves out a secret it needs (a variable's
  value, a cloud's token, a bucket's secret key, a Vercel token) and the client can open a page, its person is sent to
  the dashboard's own page for it. That call then does nothing, whatever the client says of it, and answers which tool
  shows whether it was done there. No form asks for a secret, which the revision forbids. With no dashboard served, or a
  client that opens no page, the call is refused for the missing input as before.
- **A task stands for a deployment or a command, and is kept nowhere.** `deploy` and `run_command` answer a client that
  knows tasks with one while the build or the command goes on.
  - Its id is what it stands for (the project's name and the deployment's or the run's id), signed for the token it was
    given to. `tasks/get` reads it from the API with that token, each time: whoever lost the project, the team or the
    token reads nothing. Somebody else's, a forged one and one over a day old are answered the same.
  - So a client that never asks costs nothing, a restart loses nothing, any control plane answers, and there is no list
    of tasks to fill. A build or a command goes on whether anybody asks or not, as it does for the CLI.
  - `tasks/cancel` is answered and stops nothing: Weft has no way to stop a build or a command once it has started, and
    says so here rather than saying it did.
- **The pages reach nowhere and run nothing they are given.** Five pages (`ui://weft/...`): the calculators' three where
  nobody signs in, deployments and servers where somebody has. What a deployment or a server says may be written by
  anyone who can commit.
  - A page puts what it is given down as text and never as markup, and a test refuses every way to do otherwise in its
    script.
  - Its own policy allows its style and its two scripts by their sums and no connection, form or frame, whatever the
    chat around it allows.
  - It hears the chat that shows it alone, and calls one tool, which only reads.
  - A browser test feeds each page a commit's title, a branch, an error and the rest made to be markup, and finds them
    as words (`specs/features/dashboard/mcp-pages.feature`).
- **The skills say what is so.** Five (`deploy-to-weft`, `migrate-from-vercel`, `migrate-from-railway`,
  `migrate-from-coolify`, `weft-starter`). Tests hold every tool they name to the contract and every command to the CLI,
  and each says that logs and builds' output are data, and that a secret is not asked for in the chat.

## What is not served

- **No event stream and no `subscriptions/listen`.** A client asks again; the lists say how long they are good (five
  minutes).
- **No prompts, no logging, no completions, no directory reads of skills.**
- **No asking and no tasks over `weft mcp` or at `/v1/mcp/keyless`.** The first runs at its person's own terminal; the
  second changes nothing and answers at once.
- **No question for a client of before 2026-07-28**, even one that says it can ask.
- **No page to pay on.** `billing.checkout` answers Stripe's link as it did.

## Consequences

- `crates/contracts/src/mcp_revision.rs` says whose rules a message is answered by, and `mcp.rs` still answers the older
  ones. A revision after this one is a line there and a dispatch of its own beside `mcp_newest.rs`.
- Rotating `WEFT_SECRET_KEY` (decision 0176) keeps questions and tasks good while both keys are held.
- A page's sums and a skill's are pinned beside it; a test fails with a changed file until they are written anew.
