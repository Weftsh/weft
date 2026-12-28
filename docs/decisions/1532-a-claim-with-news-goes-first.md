# 1532: A claim whose team changed while it waits goes before those of teams where nothing did

Date: 2026-12-28. Status: accepted. It amends 1412 on the order places are given in. Issue #1532.

## Question

Since 1412 agents' claims have four of ten connections, and stand in one line for them. A promote made just as its server had
claimed again was served after the claims of every other server had been looked at, nine seconds later. In which order are
places given?

## Decision

- **A claim whose team changes while it waits for its first place goes next** (`door.rs`), a claim for work and one for
  deliveries alike. The others go in the order they came.
- **After one that went past others the first of all goes**, news or none. So a team that changes all day has every second
  turn at most, and each claim has a place in the end (`EachHasItsPlace`, `specs/tla/ClaimPlaces.tla`).
- **The one that has left the door already goes before it**: as in 1412 one that is new stands in line for a place, beside
  what is begun. It is one claim, whoever's.
- **Whose a claim is, its key says**, which is checked in memory before anything is asked. A removed server's key can so ask
  a turn earlier to be refused, and never have more than every second turn.
- **News is what the team's counter says** (`Changes::any_since_now`), the one that wakes held claims, so a change made on
  another control plane counts too. It is looked at as a turn is given: nothing wakes, and nothing is asked of the database.
- **Reports keep their order** (1416), and the routing table a server reads after a claim answered `changed` is one: it waits
  its turn in the reports' line, so a promote can wait a second time there. News as counted here would not put it first:
  the change was made before that call came.

## Measured

Flow 210, `50 50 apart`: two teams of 50 servers and 50 projects, ten connections, 70 ms a trip, a build waiting in each
team, a release in stages. A real server of a third team, six tries a row, all three versions at the same time, each on a
stack of its own. Seconds until its router serves a promote, middle and highest:

| | Before 1412 | With 1412 to 1428 | Since |
| --- | --- | --- | --- |
| 15 to 28 s after another | 0.7, 1.0 | 0.6, 4.4 | 0.8, 1.1 |
| three seconds after another | 0.9, 2.2 | 7.7, 8.1 | 0.8, 0.9 |

With each server saying once a minute how its apps are too, as `two-teams.mjs` does since 1416, three stacks each and
eighteen tries a row: the first row 5.9, 22.2 before this and 0.9, 18.6 since, the second 16.5, 35.6 and 0.9, 25.4.

## Why not

- **News always first**: a team that changes all day would keep the others' claims waiting for good (`must-fail-news`).
- **A place kept free for claims with news**: one of four, and idle nearly always.

## What is accepted

- A change of one team wakes all its held claims, and those are begun: they go before every claim at the door. With the
  second load, which ten connections do not carry, servers read offline at moments, their apps start elsewhere, and
  hundreds of claims look again: a promote made just then took up to 25 seconds, and 36 before. In those three runs servers
  read offline 45 times before this, and 8 since.
- With 50 servers of one team changing at once, a promote of that team waits among them: all have the same news.
