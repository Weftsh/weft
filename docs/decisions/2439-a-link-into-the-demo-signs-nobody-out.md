# 2439: A link into the demo signs nobody out, and its mark says that it is the demo's

Date: 2026-12-30. Status: accepted. Issue #2439, of epic #2430. It adds to 0259 and 2431.

## Question

Somebody signed out opens the demo from the sign-in page and walks through the dashboard. How does their browser get
there without taking a signed-in person's session, and how does a page know that it is in the demo before it asks for
something the demo refuses?

## Decision

1. **`GET /v1/auth/demo` gives a browser a new `demo_` session and its mark**, for as long as a sign-in's (12 hours),
   and goes to the dashboard. Without the demo it is 404.
2. **A browser that is signed in keeps its session**, on a team or on none, and goes to its own dashboard: any site may
   send a browser to that address. Where the store does not say whether it is signed in, nothing is set, and a page says so
   (503).
3. **The demo's mark starts with `demo_`**, before the digest 0259 has. A sign-in's starts with `sha256:`, so the two are
   never taken for one another. A script reads it before anything has answered, and so a page the demo has no samples of
   asks for nothing. The mark still opens nothing.
4. **The 401 of `auth.whoami` says that there is a demo**, in the header `x-weft-demo`, to a browser alone. The sign-in page
   asks for nothing more.
5. **To `KeptAnswers` it is one more sign-in**, on a team nobody is moved to or from: a new mark each time, cleared by
   leaving. The control plane keeps no session of it, so one that was left would still be answered. Its answers come under a
   mark the browser no longer has, and are dropped as any late one is (rule 2).

## Not chosen

- **A cookie of its own for the demo.** A browser could then be in the demo and signed in at once (2431, point 4).
- **To wait for `auth.whoami` before a page reads.** Every page of every team would be a round trip slower.
- **To ask first whether there is a demo.** It is one more request on the page that has to be there first.

## What is left

Two answers on their way at once are kept in the order they come. If somebody opens the demo in one tab while GitHub sends
them back in another, the demo's may come last, and they sign in again. Two sign-ins at once do the same today.
