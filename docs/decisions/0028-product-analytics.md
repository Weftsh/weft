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
  first-touch UTM parameters and the site a visitor came from, as weft.sh put them on the link (kept in the
  sign-in cookie through GitHub's round trip; only those keys, each cut to 200 characters); `$identify` with the site's anonymous
  `visitor` id when the link carries one, so the visits before sign-in join the team's events;
  `server_connected` on a server's first call; and `live_url` whenever production goes live, `first` on a
  project's first.
- **By team, never by person**: events go under the team's id; no login, name or address is sent.
- **Behind a port** (`Analytics`), with a recording fake and a PostHog adapter (`weft-adapter-posthog`, one
  `POST /batch/` per batch with the project's key, which is public by design). Sending is on the side: a
  failure is logged and changes nothing a request does.
- **Off unless set**: only a control plane given `WEFT_POSTHOG_KEY` (and `WEFT_POSTHOG_HOST`, PostHog's US
  instance by default) sends anything. A self-hosted one sends nothing anywhere.

## What this leaves for later

- The site putting PostHog's anonymous id on sign-in links as `visitor`, which the control plane already
  takes.
- Consent: what the hosted product asks of visitors and members before product analytics, decided with the
  hosted terms.
- Group analytics (a team as a PostHog group) once there are teams of several people.

## Changed 22 December 2026: the site a visitor came from, not the page

weft.sh kept the whole address a browser gave for the page a visitor came from, with its path and query where that site
allowed it: in the sign-in link, in `signed_in`, and in what PostHog's own script sends of a visit. What a person was
reading or searching for is not what attribution asks. It asks which site sent them.

- `cameFrom` (`web/site/src/scripts/came-from.ts`) reads it once, before PostHog's script loads, and keeps the site alone
  (`https://x.com/`, the form browsers send by default, so a breakdown by site reads as it did). From then on the page
  itself says no more, so PostHog's events and its requests for flags hold the site too.
- UTM parameters and a referral's `?ref=` code (decision 0198) are what the link's maker wrote, and are kept as they were.
- Semgrep's `page-a-visitor-came-from` (decision 0119) refuses any other reading of `document.referrer`.

What PostHog was sent before stays there until its operator removes it, and a browser that visited before keeps the page
in PostHog's own cookie for as long as that lasts.
