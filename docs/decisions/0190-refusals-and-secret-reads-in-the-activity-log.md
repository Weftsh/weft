# 0190: Refusals and reads of secrets are in the activity log

Date: 2026-12-13. Status: accepted. Changes decision 0029 (every change is in the activity log).

## Question

Decision 0029 wrote every change into the team's activity log under who made it, and left out reads and refused
requests. The PRD asks for "every allow and deny written to an access log" of previews, which the routers do (0059);
the threat model's gap 15 asked the same of the API. A team could not see an agent token trying what it may not, or
who read production's variables: the two things it most needs when a token or a laptop goes missing.

## Decision

- **A refused request is written down as refused**: a request the control plane answers 403 from a caller it knows (the
  operator's token, a member's token or session, an agent token, an app's own key) goes in the caller's team's log as
  `<operation> <path> (refused)`, not done, with the refusal's own words as why, as the caller was told them. A
  refusal carries its words to the log inside the answer's extensions, which never leave the server
  (`bins/control-plane/src/audit.rs`), as a dry run's mark does.
- **Once a minute at most** for each caller and operation: refused the same operation again within the minute, a caller
  is not written again by that control plane, so a script that loops cannot push the team's changes out of sight. The
  count is the one the API's rate limit keeps (`RateCounts`, one a minute), in memory and bounded as that is; nothing is
  shared between control planes, so with several, each writes at most one a minute.
- **A read that hands out a secret is written down**: `env.pull`, which answers variables' values, and
  `servers.install_script`, which carries a server's install key (`SECRET_READS`, each held by a test to a read the
  contract offers). Other reads are not, as before: they would bury the changes, and they reveal nothing a member
  cannot see.
- **What a person does on a page, too** (changed 21 December 2026): no operation of the contract does it, so the layer
  that writes changes down never sees it. Joining a team that asked them, connecting an installation of the GitHub App
  and taking a token for `weft login` or an MCP client are each written under their login (`audit::on_a_page`).
- **Never a value**, as before: an entry names the operation and the path, and a refusal's why is the control plane's
  own message, never anything the request sent.

## Consequences

- `weft activity`, MCP's `list_activity` and the dashboard's Activity show refusals and secret reads beside changes,
  with no change to the contract: an entry is still who, what, why and whether it was done. An app's own requests that
  succeed stay its traffic, out of the log (0057); one refused is written, as any caller's is.
- A request refused before its caller is known is in no team's log: a token nobody issued (401), a browser's session
  sending a change from another site, a person signed in on no team. The control plane's rate limit (0184) and its
  output are where those show.
- How often a caller was refused within a minute is not kept, only that it was.
- No model: the once-a-minute count is one lock in one process, and two control planes writing an entry each is the
  most it allows, which is what this decision says.

## Changed 21 December 2026: refusals cannot push a change out of sight

"Once a minute for each caller and operation" held for a script that asked for one operation again and again, and not
for one that asked for each of them: an app's own key is refused more than a hundred, so a broken-into app wrote a
hundred entries in seconds and nothing but them was left among the newest 50 that `activity.list` answers.

- **At most five refusals a minute are written for one caller**, whatever it asks for, then one entry that says it was
  refused more (`asked for more (refused)`).
- **What was done and what was not have a share each of `activity.list`**: the newest 50 changes, and the newest 50 of
  what was refused or was a dry run, in one list, newest first. However long a caller is refused or tries things out,
  the team's changes stay where they were. The list still has no way to ask for older entries; a caller whose changes
  are accepted can still make 50 of them.
- **A path nobody can read is refused before anything else** (`400`): one whose `%` is not two hex digits, or stands for
  no UTF-8. It was written down as it came, and the browser's `decodeURIComponent` throws on it, so one such entry kept
  the dashboard's Activity from drawing. The dashboard reads the entries written before this as they are (`decoded` in
  `web/sdk`, which `cargo xtask check` holds its pages to).
- `SECRET_READS` is now the contract's list (`weft_contracts::secrets`, decision 0042), with `env.export` on it.

## Changed 21 December 2026: a removal of what was not there is not one

Deleting a network, a token or a variable that does not exist is answered as a success, so that a retry is, with
`deleted`, `removed` or `revoked` false, and the log said that the member had deleted it. Such an answer is marked on
its way out as a dry run's is (`crate::analytics::removal`), and written down as not done: `networks.delete
/v1/networks/shop (nothing there, not done)`. The answer itself is as it was. `removal-unmarked`, an ast-grep rule,
refuses a handler that sends one of those fields without it.
