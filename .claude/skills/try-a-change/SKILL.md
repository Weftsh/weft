---
name: try-a-change
description: Use a change to Weft by hand on the real programs, as QA does. Use when asked to "try this on the real programs", "does this really work?", "run it for real", "test this by hand", "walk this flow", "QA this branch" or "try the migration on real data", and before a change to what a user meets is called done. For pictures of a screen, use screen-pictures.
---

# Try a change on the real programs

Tests say the code does what its author thought of. This finds what they did not think of: use the change as the person it
is for would, and believe only what the programs answer.

## Start

1. Write down what to try before starting anything: the issue's "Done when" lines, or without an issue what the diff
   (`git diff --stat origin/main...`) changes for a user.
2. Read `tools/factory/stack.sh --help`, then bring the stack up with it, in the background. Its last line says whether it
   is up and what to run next. If the change has a migration, read "A migration" below first.
3. Find the flows the change touches: `grep -n "<word>" docs/e2e.md | cut -c1-200`, then read only those sections. They
   have the commands and what each should show. An old one may be out of date: use the address the CLI prints now.

## What to look at

- **Each "Done when" line**, one by one, with the command or the click that shows it. A line you could not try is said to
  be untried, never passed.
- **Each refusal.** Every way the change can say no: wrong input, nothing there, no permission, another team's, twice at
  once, a limit reached. Each says what is wrong and what to do next, has the right status, and changes nothing.
- **What stands next to it.** What uses the same function, table, screen or operation, and worked before. The same thing
  from the command line, the API and the dashboard, where it is in all three.
- **After a restart**, where the change keeps something: it is still there, and still true.
- **The logs of the programs**, for an error nobody showed you.

Something looks wrong: do the same on `main` before you call it the change's fault (`tools/second-tree.sh`). One stack
runs at a time.

## A migration

An empty database proves nothing about one. Its data has to be there first, made by the old programs:

1. On `main`, bring the stack up. Make what the migration touches, old and odd rows too: empty, very long, deleted, half
   done, a second team's.
2. Write down what the CLI and the API say of it.
3. Go to the change and bring the stack up on the same data (`--keep-data`).
4. Ask the same again. Nothing is lost or different but what the change means to change, and new things can be made.

## Say what you found

For each thing tried: what you did, what it answered, and whether that is right. Then what is broken, with the call that
shows it and what `main` answers. Then what you could not try, and why. Stop the stack if you started it.
