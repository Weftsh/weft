# 69. Diagnose a server

The stack of flow 68, its control plane started again from this tree (in memory, so octocat added again), and
`jobsy` made from acme/jobsy and deployed until its revision was ready on srv_nx. Then:

```sh
weft servers diagnose srv_nx    # "srv_nx: online", "Its agent runs 0.0.0, and last called 19s ago.",
                                # "Takes prod, preview and build.", "512 of 4096 MB set aside for its apps.",
                                # "Runs jobsy (512 MB).", "Builds are kept on each server's own disk: ...",
                                # and the line that saves it for support with --json
weft servers label srv_nx prod,preview,build
weft servers diagnose srv_nx    # now "Recent activity that names it": the label, by the operator's token
weft --json servers diagnose srv_nx > srv_nx.json   # no add_key; neither the operator's token, the agent's,
                                # nor the control plane's key in it (each searched for by its value)
weft servers diagnose srv_nope  # "no server srv_nope in this team", exit code 5
```

`weft mcp`, initialised and asked for its tools, listed `diagnose_server` with one input, `id`; called for srv_nx it
answered the same bundle, jobsy on it.

Then the dashboard, built from this tree and served by that control plane, signed in as octocat through the GitHub
stand-in, at 1280 and 390 px: srv_nx's row on the Servers page had Diagnose beside Drain and Remove, in their style.
Pressed, the browser saved `weft-srv_nx-2026-12-05.json` (the same bundle, jobsy and the label in it, no `add_key`,
and none of the three secrets, searched for by value), and a line under the row's buttons said "Saved
weft-srv_nx-2026-12-05.json. Send it to support: nothing in it is secret." Nothing scrolled sideways on the phone.
The first look had the button as a bordered one, larger than Drain and Remove, and stretched by what it said: it is
drawn as they are now, and what it says has a line of its own. Last run 5 December 2026.

## Last run

- Date: 2026-12-05
- Flow: Diagnosing srv_nx: what it takes, its memory, its apps and its storage, and a bundle for support with `--json` that holds none of three secrets searched for by value; MCP's `diagnose_server`; the dashboard's Diagnose saving the same bundle as a file
- Result: Pass, after a fix found by looking (the button was drawn larger than its neighbours)
