# 0240: what every agent reads is small

Date: 2026-12-22. Status: accepted.

## Question

Building Weft with agents spent far more tokens than the work asked for. Where do they go, and what keeps them down?

## What was measured

One day's work on this repository, 17,010 calls of the model, counted from its transcripts, a token written to the cache as
1.25, one read from it as 0.1 and one answered as 5:

- An agent began with about 122,000 tokens before it had done anything, 47,000 of them `CLAUDE.md`, which was 140,000
  bytes: 60,000 of known fixes and 34,000 of the crate map. The starting load was 46% of all context read.
- 91% was spent by agents, 189 of them, and 9% by the session that started them.
- 48% of what was written to the cache was a whole context written again after a wait of 5 to 60 minutes, most of them for
  one build queue on four processors.
- 73% of what tools printed was files read whole; compilers and tests were 3%.

## Decision

- `CLAUDE.md` holds what every change needs, under 10,000 bytes, and says where the rest is. The rest is in `docs/working/`,
  moved there word for word. Known fixes are looked up (`tools/known.sh <word>...`), never read through. The crate map is a
  few words a crate; `cargo xtask map` prints it in full.
- `cargo xtask check` refuses `CLAUDE.md` over that size or sending its reader to a file that is not there, an agent in
  `.claude/agents/` with every tool or a long brief, a file in `.claude/skills/` of 60 lines or more or naming a script in
  `tools/` that is not there, and a decision from this one on over 4,000 bytes.
- `.claude/agents/` has three that begin small, each with two to four tools, for where one fits: `fix`, `review` and `walk`.
- `.claude/settings.json`: what a command prints is cut at 10,000 characters, the rest kept in a file to search (27% of
  what tools printed was past that), seen to work, as were the agents' own `model` and `tools`. `autoCompactWindow` (200,000
  tokens) and `workflowSizeGuideline` (small) are set as documented, and nobody has seen them take effect yet.
- How to work is in `CLAUDE.md`, "Spending few tokens": one small pull request at a time, its diff read once and then
  what came after, the gates run in the background before a push, and nothing waits inside an agent.

## What it does not do

A setting here turns off neither the plugins nor the connectors of the account a session runs under: tried, and the start
was the same to the token. That is for whoever owns the account. No gate counts the tokens of a session either: measure
again after a week of work, the same way.
