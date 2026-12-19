Feature: Signed-in members can send in-app feedback to PostHog
  The dashboard header provides a lightweight Feedback button and modal for signed-in members.
  Submissions post same origin to `POST /v1/feedback` (keeping the dashboard's strict Content-Security-Policy
  intact), which checks origin, authentication, payload size and per-minute rate limits before forwarding
  `weft_feedback_submitted` to PostHog with `product: weft`, `source: weft-frontend` and `surface: dashboard`.
  Events are attributed to the team's id with only the page path (query string and fragment stripped) and never
  a person's login, name or address (decision 0028).
