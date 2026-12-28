# 0028: Product analytics: every operation, and the funnel's last steps

Date: 2026-12-02. Status: accepted.

## Question

The PRD tracks the funnel "visit → CTA click → GitHub sign-in → server connected → first live URL, with UTM
and referrer kept through sign-up" in PostHog, and gates every pull request on "PostHog event for every new
user action". The site sends its half (decision 0010). What does the control plane send, how does a new
operation get an event without anyone remembering, and what does a self-hosted control plane send?

## Decision

- **Every operation is an event named by its id in the contract** (`projects.create`, `servers.label`): a
  layer inside the token check maps each request's matched route to its operation (`operation_at`) and, when
  the answer is a success, sends that event with who made it (`operator` or `member`). An operation added to
  `OPERATIONS` is counted the day it lands; a test proves every operation maps to an event of its own, and a
  refused request sends nothing.
- **The funnel's steps the control plane sees**: `signed_in` when someone signs in with GitHub, carrying the
  first-touch UTM parameters and referrer the site put on the link (kept in the sign-in cookie through
  GitHub's round trip; only those keys, each cut to 200 characters); `$identify` with the site's anonymous
  `visitor` id when the link carries one that is a UUID, as PostHog makes them, so the visits before sign-in join the
  team's events (anything else in its place is dropped, and the sign-in goes on);
  `server_connected` on a server's first call; and `live_url` whenever production goes live, `first` on a
  project's first.
- **Which teams still run an app** (added 2026-12-24, issue 558): `team_active`, once a UTC day for each team with at
  least one live production app or a plan that is on, so that a team whose app is stable and rarely deployed is not
  taken for one that left. It carries, as text, `live_apps`, the projects with something in production that is neither
  stopped nor taken down, on a server that called within 24 hours and is not retired; `servers`, the team's connected
  servers as billing counts them; and `paying`, whether the plan is on, `false` where nothing is billed. Every control
  plane looks a minute after it starts and then every half hour. The team's day is taken in the store of idempotency
  keys before the event is sent (`specs/tla/TeamActive.tla`), so one that is not sent is logged and not tried again that
  day. A team with neither takes no day and is looked at again (`crates/application/src/team_active.rs`). Each read is
  one for every team (issue 1234), so where one fails no team's day is taken, and all are looked at again half an hour
  later.
- **How long each operation took** (added 2026-12-24, issue 402): its event also carries three numbers, sent as JSON
  numbers so that PostHog can take the slowest twentieth of them: `took_ms`, all of the request from before its token
  is checked; `database_ms`, how long it waited for its statements; and `database_statements`, how many it ran, as sqlx
  tells of them (it tells of no `BEGIN`). Nothing else is added: no statement's words, no name, no address. The same
  times are on the answer, in the `Server-Timing` header, for whoever has the browser's network panel open. Only a
  caller the token check let in is told: how long a refusal took is nobody's business. What a request leaves running
  after its answer is not counted (`bins/control-plane/src/timing.rs`).
- **What a plan brings in** (added 2026-12-24, issue 556): `plan_started` and `plan_lapsed` (decision 0087) carry
  `servers`, the team's connected servers; `monthly_usd`, the plan's price for that many before any discount (`5.00`,
  `29.00`); `currency` (`USD`); `interval` (`month`); and `discounted` (`true` or `false`), whether the subscription has a
  discount that still runs. They are sent as text, which PostHog reads as a number when it sums. They are read on the
  side as the plan moves, so nobody who pays waits for them: what cannot be read is left out, the event is sent without
  it, and the log says so (`bins/control-plane/src/plan_moved.rs`).
- **By team, never by person**: no login, name or address is sent, and no team's or project's name. A person's own team is
  named after their login (`team_gh_<login>`), so events go under an id that says nothing of who the team is, and that
  nobody outside can work out (added 2026-12-24, issue 964): `anon_` and the first 24 hexadecimal characters of SHA-256
  over a key and the team's id (`bins/control-plane/src/analytics_id.rs`). A property that names a team holds that id too,
  and one that names a project the project's id. No property holds an error's own words, which may name the address
  asked: `production_down` says the status that came, or `no_answer`, and the team's activity log says why.
  - What a property holds has a type, `Property` (`crates/domain/src/analytics.rs`, added 2026-12-27, issue 1216): a word
    of Weft's own code, a number, a yes or no, or an id that names nobody. Text from outside does not compile, unless its
    line names its kind, one of `Outside`, where each kind says what it can hold and why it may leave. A team's id goes in
    as `AnalyticsId`, which is made of a number, so that no login can be put in its place.
  - The key is made once, by the migration, and kept in the database (`analytics_key`, one row), so every control plane on
    it makes the same ids and `WEFT_SECRET_KEY` may change (decision 0176) without changing one. A plain hash would not do:
    logins are public, so anybody could try them all. A random id kept for each team would need a table of teams, which
    there is not, and a write as a team's first event is sent.
  - With a PostHog key and that key unreadable, the control plane does not start: ids of another key would count every
    team as new. Without a database the key lives as long as the process.
  - Events sent before stay under the old ids, with no alias to the new ones: an alias would send the login once more.
  - Whoever runs the control plane finds a team's id with the query in `docs/self-hosting.md`.
- **A visit is joined to the sign-in after it, except from the EU, the EEA, the UK and Switzerland** (added 2026-12-25,
  issue 557), so that each channel can be judged by who went live and who paid. Nobody is asked for consent: whoever may
  need to be is left unjoined, and `/privacy` says so.
  - Once PostHog has loaded, the site puts its id for the visitor on every link to sign-in as `visitor`.
  - The first UTM parameters and outside referrer are kept in the browser for 90 days from when they were written. A visit
    with UTM parameters of its own takes the place of all that was kept, so that two campaigns are never mixed; no other
    visit changes them or their time (`web/site/src/scripts/first-touch.ts`).
  - Where a visitor is, their browser's time zone says; nobody's address is asked. In doubt, as with `UTC`, they are not
    joined, and all of `Europe/` counts, also its few zones that are in none of the four
    (`web/site/src/scripts/joined-zones.ts`).
  - For them PostHog keeps its id in memory alone, what an earlier visit left is removed before it starts, and a link to
    sign-in carries only the UTM parameters of the page's own address and the referral code, whose cookie works for
    everyone as before (decision 0198).
  - Experiments run among joined visits only (added 2026-12-25, issue 1176). An unjoined visitor is somebody new to
    PostHog on every page: they could see other words from one page to the next, and each page would count one more
    person who can never sign in as that person. They see the words the site was built with, and no flag is read.
    PostHog's script asks for none either (added 2026-12-25, issue 1202): it puts every flag it was told of on each event
    after, so they would count in a variant they never saw. Whatever else in PostHog rides on flags, such as survey
    targeting, is therefore off for them too.
- **Behind a port** (`Analytics`), with a recording fake and a PostHog adapter (`weft-adapter-posthog`, one
  `POST /batch/` per batch with the project's key, which is public by design). Sending is on the side: a
  failure is logged and changes nothing a request does.
- **Off unless set**: only a control plane given `WEFT_POSTHOG_KEY` (and `WEFT_POSTHOG_HOST`, PostHog's US
  instance by default) sends anything. A self-hosted one sends nothing anywhere.

## What this leaves for later

- Group analytics (a team as a PostHog group) once there are teams of several people.
