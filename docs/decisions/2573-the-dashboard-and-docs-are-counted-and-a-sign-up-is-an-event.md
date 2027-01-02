# 2573: The dashboard and docs are counted, and a sign-up is an event

Date: 2027-01-02. Status: accepted.

## Question

PostHog receives the marketing site's pageviews, and none from `app.weft.sh` or `docs.weft.sh`, no
sign-up event, and almost no event carrying `environment` or `release`. The funnel — visit, sign-in,
server connected, first live URL — can be read at its first and server-side steps, and nowhere between:
what a signed-in person does in the dashboard is dark. How is the funnel made whole?

## Decision

**The dashboard starts PostHog itself, with the site's project key, and joins the visitor by cookie.** A
key baked in at build time (`PUBLIC_POSTHOG_KEY` / `PUBLIC_POSTHOG_HOST`, mapped in `next.config.mjs` as
the site's are baked into its pages) starts `posthog-js` in the dashboard with
`cross_subdomain_cookie: true`: the visitor's id is kept in a cookie on the root domain, so the site and
the dashboard read the same visitor. A dashboard built without a key sends nothing anywhere. Whoever may
not be joined (decision 0028) is not: their id is kept in memory only, and they are never identified — the
site's rule, word for word.

**Identity is the team's analytics id, and only that.** `auth.whoami` now hands the dashboard the team's
`AnalyticsId` — the id every backend event for the team already goes under, made of a number alone, naming
nobody (decision 0028). On sign-in the dashboard calls `posthog.identify` with it, once per team. A login
or a team id is never sent: a person's own team is named after their login, and neither belongs in
analytics. The backend's own join is unchanged: a sign-in link's carried visitor id still becomes a
`$identify` at the callback.

**A sign-up is a backend event, because only the backend knows.** `user_signed_up` is captured at the
GitHub callback, on the sign-in that lands a person on a first team they were not on before — the same
`new_team` the referral attribution reads. It goes under the new team's analytics id with the standard
tags. No client can know an account was created rather than returned to, so no client fires it.

**Every event, frontend and backend, carries the same four tags.** `product` and `app` (`weft`), and
`environment` and `release`. The control plane adds them in its one capture path, from `WEFT_ENVIRONMENT`
(`production` unless it says `preview` or `development`) and its own release (version and commit, decision
0060). The frontends register them: the dashboard's from its hostname and its baked `PUBLIC_RELEASE` (the
workflow sets it to the commit), the site's likewise — and the site now names its surface by the name it
was reached under, so the same build answering for `docs.weft.sh` counts its pageviews as `docs`, not
`site`. `docs.weft.sh` itself goes live by the standing procedure (decision 0269); this change only makes
its pageviews count correctly from the day it does.

**The dashboard's page policy names the analytics origin.** A page's Content-Security-Policy allows
connecting only to itself and the platform's domains (decision 0120), which would refuse PostHog's host.
Where the control plane is itself configured to send analytics (`WEFT_POSTHOG_KEY`), the dashboard pages
it serves name that host's origin in `connect-src` too; where it is not, no new origin is named.

## Scope

- The site's own pageviews, its CTA events and its carried-visitor join are unchanged, apart from the
  root-domain cookie for joined visitors and the added tags.
- Error reporting is unchanged: the dashboard's errors still go to the control plane's own report path,
  and the control plane's `$exception` events are not retagged here.
- What can only be seen after this deploys: real ingestion in PostHog project 729694 — dashboard and docs
  pageviews arriving, and a visitor's two sessions reading as one person. The checks here prove the events
  leave the app with the right names, ids and tags against a stand-in endpoint, not PostHog's side.
