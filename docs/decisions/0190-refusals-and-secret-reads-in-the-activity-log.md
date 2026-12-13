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
