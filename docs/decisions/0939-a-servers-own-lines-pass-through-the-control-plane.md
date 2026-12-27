# 0939: A server's own lines pass through the control plane, while its team has it switched on

Date: 2026-12-25. Status: accepted. Issue #939, of epic #225. Extends 0028, 0172, 0252 and 0262.

## Question

When a deploy or a freeze goes wrong, why is often only in the lines of the agent or the router, on the customer's own
server (decision 0172). The control plane sends its own lines to its operator's PostHog (0262), cleaned (0252). How do a
server's get there, and who says that they may?

## Decision

- **From the router to the agent to the control plane to PostHog.** No server holds PostHog's key or knows its address:
  whoever has the server has all that is on it. The agent hands lines in at `POST /v1/agent/weft-lines`, called as every
  agent route is.
- **Only because its team switched it on.** The switch is kept with the server and read for every batch, so off holds from
  the next one on. There is no other list. For a server that is off, one with no record, and on a control plane that does
  not send its own lines, nothing is passed on. A switch that cannot be read passes nothing on either, and the call is
  answered 503.
- **The answer says from which level to go on sending** (`lines_from`), the level the control plane sends its own from.
  Without it the agent is to stop.
- **Whose a line is comes from the caller's key.** `server` and `team` are set by the control plane over whatever the line
  says.
- **A line is cleaned here as the control plane's own is**, whatever its server did to it before: the agent may have been
  changed. A line from a module that is not one of Weft's in that program, or of a level this release does not know, is
  dropped and counted. One dated more than five minutes ahead gets the time it came.
- **Text too long to be read whole** (4,096 bytes) is kept as far as its first line and its last whole word: half a key no
  longer reads as one.
- **The limits**: 100 lines and 512 KB a batch, 2,400 lines a minute for a server, 1,024 lines waiting for PostHog, in a
  buffer apart from the control plane's own.
- **Lines are dropped, never sent again**, here or by the agent. A batch is answered once its lines are in
  the buffer, or dropped, and never waits for PostHog. Taking one writes no line of its own.

## The agent (2026-12-27, issue #268)

- **Off until a claim's answer names a level**, after a restart too; a batch's can only stop it (`LinesSwitch.tla`).
- **Sent**: its own lines, with the job's ids, cleaned first (0252). **Never**: libraries', the runtime service's, a panic's
  text, why a build failed.
- **Nothing waits.** It holds 1,024 lines in memory, none over 16 KB, and a call ends after 10 s. The journal alone
  says what was dropped.
- **The router's lines** too: 1336.

## What is left

- A project's id in a line, as a job's or a deployment's, is the server's word. Its team and its server are not.
- A plain word in a message, outside quotes, passes, as 0252 says of every line, and so does a number in a field that is on
  the list. So a changed agent can have its own server's words and numbers reach the operator, under its own team.

## Who switches it, and what they are told (2026-12-27, issue #267)

- **`servers.weft_logs`**, `on` or `off` and no other word for them, asked of whoever may label a server: the team's
  members and the operator's token. An agent's token, an app's key and a client let in to read are refused.
- **The answer to `on` is what the team agrees to**, in words: whose lines, from which level, what is never sent, and that
  they go to the PostHog project of whoever runs this control plane.
- **`on` is refused where nothing would be sent**: on a control plane that does not send its own lines, and for a removed
  server. `off` never is.
- **Another team's server, one that does not exist and one whose agent never called** are refused in the same words.
- **The activity log says which way**, beside the operation and its path, which are the same for both.
