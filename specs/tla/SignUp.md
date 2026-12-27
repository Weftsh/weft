# `SignUp.tla`

## What it models

Open sign-up (decision 0041; `Accounts::team_of` in `crates/application/src/accounts.rs`): a person's requests running
at once (two tabs, the dashboard's reads, `weft login`), each reading which teams they are on and, finding none and
nobody asking them, founding a team (`AccountStore::found_team`); a member of another team asking them onto it, and
taking that back; them saying yes to it (`InvitationStore::accept`), or starting a team of their own instead; a
co-member removing them from every team, meanwhile; the team named for their login founded, or not, by an account that
had the login before them

## What was checked

**Yes**, every CI run that touches a spec: every state of `SignUpMC` (1,546 of them: two requests, each running again
and again), with liveness. Five designs must break: a team with a new id for each request (two requests at once make two
teams), joining them up only as they sign in (removed from every team, they stay on none), and adding whoever is on no
team to the team named for their login, as it was, which put a removed founder back on it and an account that takes a
login on the team its last owner left; and a member adding them outright, as it was, so they act for a stranger's team
they never said yes to

## What `SignUp` claims

- `OneTeamMade`: however a person's requests interleave, sign-up makes one team for them, and one more once they are
  removed from it. Founding is one step of the store's (`AccountStore::found_team`), which finds them on a team or puts
  them on one; in Postgres a lock of that GitHub account's own is held across both. `SignUpMC.must-fail.cfg` gives each
  request a team with a new id and looks no further, and two requests at once make two teams.
- `RemovedStaysOut`: nobody is on a team they were removed from, however often they ask, unless a member adds them
  again. The team named for a login (`TeamId::own`) is founded once (`teams_founded`); after that a team of one's own has
  a new id. `SignUpMC.must-fail-rejoin.cfg` is the design it replaced: a founder removed by the people they had added
  was back on the team at their next request.
- `NeverTheLoginsLastOwners`: an account that takes a login GitHub freed is never on the team founded under it.
  `SignUpMC.must-fail-login.cfg`, the same design, puts it there.
- `OnlyWhereTheySaidYes`: they act for no team but one sign-up made for them and one they said yes to, however their
  requests interleave with being asked. `SignUpMC.must-fail-added.cfg` is the design it replaced: whoever a member adds is
  on the team at once, so what a stranger makes on their first day is the team's that added them.
- `OnlyTheirOwn`: sign-up only ever puts someone on the team made for them, never on another (the name's prefix,
  `team_gh_`, is one no other team has: a GitHub user called `default` does not join `team_default`).
- `EndUpOnATeam`: someone signed in who keeps using Weft, and answers a team that asks them while they are on none,
  ends up on a team, even after being removed from every team they were on. That is why sign-up happens on any request
  that finds them on none, not only at the GitHub callback: `SignUpMC.must-fail-atsignin.cfg` joins them up only as
  they sign in, and once removed they stay on no team for as long as their session lasts.
