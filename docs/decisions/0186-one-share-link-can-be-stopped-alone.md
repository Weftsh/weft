# 0186: One share link can be stopped alone

Date: 2026-12-11. Status: accepted.

## Question

Share links (decision 0020) are signed by the control plane and checked by each router on its own, so nothing could
stop one link short of `weft access deny <project> share-links`, which stops them all. A link sent to the wrong person,
or a reviewer whose work is done, cost every other reviewer their link (threat model, gap 4). 0020 left "revoking one
link and not the others" and "saying who made each link" for later. How is one link stopped, and how quickly?

## Decision

- **Each link has an id and a record.** A link made from now carries an id (`shl_…`) inside what the control plane
  signs, so it cannot be moved to another link, and the control plane keeps a record of it: its project, the branch it
  opens, who made it (as the activity log names people and tokens), when, until when, and, once revoked, who revoked it
  and when. Nothing of the link itself is kept: it is the signature that opens a preview, and a record cannot be
  turned back into one.
- **`weft share-links list <project>`** lists the project's links that have not run out, newest first: id, branch,
  who made it, until when, and whether it is revoked. **`weft share-links revoke <project> <id>`** revokes one; a
  revoked link stays revoked, and revoking it again changes nothing. Listing is reading the project; revoking is held
  as making one is, to those who may change who opens production. Both are operations in the contract, so the API and
  MCP have them, and the dashboard's Access tab lists the links with a button to revoke each. `weft share` prints the
  new link's id under it. Making and revoking a link are in the activity log.
- **Routers refuse a revoked link.** The routing table lists, for each project, the ids of its revoked links, and the
  domain refuses a link of that project whose id is listed (`Denied::LinkRevoked`); the refusal is in the
  project's access log as every refusal is, and a link let in is logged with its id. A router holds the table it last
  read, so a revoked link is refused from its next refresh, within seconds, and goes on being refused while the
  control plane is down after that. A browser that opened the link keeps the link itself, not a session, and is
  refused with it. What it had open is closed with it (added 21 December 2026): a WebSocket, or an answer with no end,
  goes on after the request it came in on, so each router judges those again as it reads a changed table, and once a
  minute, and closes the ones whose request it would turn away now. The same goes for a bypass token taken back, a
  member removed, a policy narrowed and a link that runs out. An app may send an answer with no end as any type, so
  every answer that does not say its length is judged, and a stream of events whatever it says. Most such answers are
  pages an app sends as it makes them: one is cut only for access taken back while it is on its way, and not because
  its address has gone meanwhile, as the agent lets an app finish what it is answering before it stops it.
- **The table lists a revoked link until a day after it runs out**, not until it runs out. A router judges a link's
  end by its own clock: if the control plane dropped a revoked link from the table as its own clock passed the link's
  end, a router whose clock is behind would read the link as still good and no longer revoked, and let it in again
  (`specs/tla/ShareLinks.tla`: `ShareLinksMC.must-fail-prompt.cfg` breaks; the careful version holds only while the
  time it is kept covers the most the clocks differ). A day covers any server whose clock is kept by NTP, as
  systemd-timesyncd keeps it on every supported system. The list stays short: revoked links alone, each for at most
  31 days.
- **Links made before this have no id.** They work until they run out, 30 days at most, and turning share links off
  stops them as it stops every link.

- **A project has 750 at most** (`MAX_SHARE_LINKS`, 21 December 2026), counted and written in one step, as the table
  may have to list every one of them as revoked. So a link counts for as long as the table would list it, until a day
  after it runs out, revoked or not, and revoking one makes no room. One more is refused as a conflict, saying from when
  the next can be made: the day after the first of them runs out. A project that has more keeps them all.

## Why

A share link is for someone without GitHub, so it is passed around by hand: in a chat, an email, a ticket. Stopping
the one that went astray must not cost the others theirs. Keeping revocation as a list of what is refused, rather
than of what is allowed, leaves every link a router already holds working through an upgrade, and keeps the table
small. The domain decides it, as it decides every other visitor, so the same rule holds at every router.

## What this leaves for later

- When a link was last used: the router's access log says each time it let a link in, by its id, but the control
  plane does not keep it beside the link's record.
- A share link that opens production: share links still open previews only (0020).
