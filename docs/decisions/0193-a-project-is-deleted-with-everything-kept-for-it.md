# 0193: a project is deleted with everything kept for it

Date: 2026-12-20. Status: accepted. Adds to decisions 0024 (placement), 0030 (agent tokens) and 0042 (the dashboard).

## Question

A project could be made but not deleted: a throwaway app, or one made by mistake, stayed, kept its name, and kept
its apps on their servers with the memory they reserved there. Removing it by hand from the database would leave rows
behind in the tables that name a project, and a new project given the name could meet them, or the agent tokens made
for the old one, which reach a project by name.

## Decision

- **One operation**: `projects.delete`, `DELETE /v1/projects/{name}`, `weft projects delete <name>`, and a Delete
  project line last on the dashboard's Settings tab, confirmed by typing the project's name. It is the team's own, as
  making a project is (`Guard::Team`): a person or the operator, never an agent token, even one that reaches the
  project's production.
- **Everything kept for it goes, in one transaction** on Postgres: revisions, aliases, jobs, variables, logs, build
  logs, domains, bypass tokens, placements, metrics, uptime, background jobs, moves, disk writes, uploads, app states,
  network memberships, spreads, share links, production key rotations, abuse reports, takedowns, and the agent tokens
  made for the project by name. The project row is locked first. A test reads every table with a column naming a
  project from the schema, and fails if deleting leaves one out, so a new such table cannot be forgotten.
- **Servers clean up on their next routing table**: the deleted project is no longer in it, so each agent stops its
  processes, frozen ones included, forgets what it froze, and the router stops answering for it; its placements are
  gone, so its servers have the memory it reserved free again.
- **The answer** names the project and the custom domains that pointed at it, so their DNS records can be removed.

Changed 21 December 2026: a folder sent to the team's own bucket to deploy (decision 0096) goes with the project too.
Its record is all that finds its archive, and was deleted with the other rows, so the source stayed in the bucket for
good. The archive is now removed as the project is deleted, if the bucket answers within five seconds, and the record
stays, as of an upload nobody deployed: an archive may still arrive by the URL signed for it, and the uploads' sweep
removes both an hour after the upload was made (`specs/tla/FolderUpload.tla`, its `DeleteProject`). What the project
kept in the bucket beside that stays, as the team's own: its builds (`images/`, decision 0046), its caches and its files
(`blobs/`), each under the project's id. The command, and the dashboard before and after, say so.
