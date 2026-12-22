# 0219: A person is their GitHub account, not their login

Date: 2026-12-21. Status: accepted.

## Question

Decision 0013 lets in whoever signs in with GitHub under a login the team's members list has, and decision 0014 opens
a team's previews to the same logins. A login is not a person: on GitHub one can change hands, and a member who renames
their account has another. GitHub also sends each account's number, which stays with it; it was kept with the session and
compared with nothing. Who is a member, then, and what is a login for?

## Decision

- **A member is a GitHub account's number, and a login is a name for it.** A member is added by login, as before. The
  first account to sign in under it is that member from then on (`members.github_id`); one that is signed in as it is
  added is bound there and then. Another account that comes under the login later is on no team.
- **A member who changes their login stays the member.** Their next sign-in lists them under the new one, with the
  tokens they made, in the same transaction as their session starts. Where somebody else's place on the team already has
  that login (they lost it and have not signed in since), both places stay as they are listed.
- **Who someone signed in is, is asked with both.** `GitHubAccount { id, login }` is what the use cases and the store
  take for it, so asking with a login alone does not compile. A token is still kept under the login its member is listed
  by, and goes with it when the login changes.
- **A team is founded once.** Open sign-up makes someone on no team a team of their own in one step of the store's
  (`AccountStore::found_team`, `specs/tla/SignUp.tla`): `team_gh_<login>` where nobody ever founded that one
  (`teams_founded`), and otherwise a team with a new id. So an account that takes a used login does not get the team made
  under it, and neither does its founder once somebody they added has removed them: it is the team of whoever is on it.
  The last member of such a team cannot be removed, since nobody could act for it, or add anyone to it, again. (Changed
  22 December 2026: who is the last is judged in the step that removes, `AccountStore::remove_unless_last`, which takes
  a lock of the team's in Postgres. It was read first, so two members who removed each other at the same moment were
  both removed. `specs/tla/LastMember.tla` holds it, and the store's contract.)
- **Open to sign-up, being added is being asked.** Someone acts for the first team they are on, and there anyone may
  start a team, so which it is has to be theirs to say. A member who adds a login asks it (`invitations`, a table of
  its own, so that nothing which reads who is on a team takes them for a member), and its account is on the team once
  it has said yes on a page of the control plane's (`/v1/auth/join`), which names who asked and who is on the team.
  The page that answers goes on by itself (`Refresh`) to where they were going, a moment later where that is a
  preview, whose server hears of them first: a redirect would be the form's own, which browsers hold to the page's
  `form-action` (decision 0120), and a preview is on another host. Someone on no team is brought to that page as they
  sign in, `weft login` and an MCP client's consent page included, and acts for no team until they have joined the one
  that asked or started one of their own. Someone on a team already goes on acting for it, and joins the other to open
  its previews. The answer to `members.add` says where to send them (`join_at`), as Weft tells them nowhere else;
  `members.list` lists them with who asked (`invited_by`), and `members.remove` takes it back. The operator's token
  still adds a member outright, and so does everyone where sign-up is closed: whoever is let in there was let in by a
  member.
- **Previews go by the number too.** A grant carries it (`github_id`), and a server's routing table says each member's
  (`member_ids`), beside the logins it had. A router compares numbers where both have one, and logins only where one of
  them does not: a member nobody has signed in as yet, a grant signed before the upgrade, a control plane a release behind.
- **`user:<login>` in a project's policy is the first account that comes under it** (`named_accounts`), from then on, and
  until the policy names the login afresh (`weft access deny`, then `allow`). A policy names people outside the team, whom
  Weft may never have seen, so there is nothing to compare before that.

## The upgrade, and going back

- The migration learns who a member is from the sessions still kept: every one there has been, on a control plane that
  comes to this from v0.1.10 or before; those of the last 12 hours, where one that forgets ended sessions has run. A
  member is taken to be the account that had the login as they were added (the last whose session had begun by then, else
  the first after), and a policy's login the first account to sign in under it. Someone who had renamed their account,
  and signed in again since, gets the team they had before back. They act for it where they have no other; where sign-up
  gave them another team under the new login, or somebody added them under it, they go on acting for that one, as they did
  the day before, and are on the old one as someone who joined it at the upgrade. Only a session kept under the new login
  tells the upgrade that, so someone who had signed out since is back on the first of the two. A person cannot say which
  of two teams they act for, so one who wants the old one's projects has to be taken off the new one. Where nobody else is
  on it, `weft members remove` refuses that, and the operator takes the row out of `members`.
- A member no session is kept of is the first account to sign in under their login from then on, as one just added is.
- The release before reads and writes members by login, and leaves `github_id` empty for those it adds. Nothing it reads
  has changed, and what it leaves empty is filled at that person's next sign-in here.
- Everyone on a team as the control plane is upgraded stays on it. The release before does not know of an invitation: gone
  back to, it gives whoever is asked a team of their own, and adds at once; the invitation is there again after.
- An MCP client's code (a minute long) sealed by one release and exchanged at the other is refused, and the client signs in
  again.

## What this leaves

- A login added, or named by a policy, that changes hands before its account has ever signed in here belongs to whoever
  signs in first. Only a number would tell them apart, and the person who adds them knows a login.
- `org:<name>` and `team:<org>/<team>` in a policy are names GitHub can give away as well. GitHub is asked which of them
  someone is in within the hour (decision 0072), and says it by name.
- Someone a policy names by `user:<login>` who changes their login has to be named again.
- A new account under a login a member still has here cannot be added by it until that member is removed, or signs in
  under their new one.
- A referral code (decision 0198) is still kept by login. Someone who came by a referral's link and is asked onto a team
  as they sign in counts for nobody, though they start a team of their own on that page.
