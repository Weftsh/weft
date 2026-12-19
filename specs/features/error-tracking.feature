Feature: Errors are tracked in PostHog, labeled by where they came from
  Where the operator set a PostHog key (decision 0028), the control plane's panics and its answers of 500 or more
  go to PostHog's error tracking as `$exception` events with `source: weft-backend`, and every other event it sends
  carries `source: weft-backend`, `product: weft` and `app: weft` too, as does every `$exception`, so Weft's events
  are told apart from other products' in the shared PostHog project. The dashboard's unhandled browser errors are posted, same
  origin, to `/v1/client-errors`, which forwards them as `$exception` with `source: weft-frontend` and
  `surface: dashboard`; the marketing site captures its own with `product: weft`, `source: weft-frontend` and `surface: site`.
  What is sent names the error and the route's pattern, never a request's body, headers or query string, and never
  a person's name or login. A self-hosted control plane with no key sends nothing.
