# 0262: How the control plane's own log lines reach its operator's PostHog

Date: 2026-12-24. Status: accepted. Extends 0252, which says what of a line may leave, and 0028.

## Question

An operator reads in PostHog that a request failed (decision 0028), and why only in the control plane's own log. Lines
cleaned by decision 0252 may leave. Who turns that on, which lines go, and what happens when PostHog is slow or down?

## Decision

- **Off unless the operator says so**: `WEFT_POSTHOG_LOGS=1`, beside `WEFT_POSTHOG_KEY`, whose project they go to.
  `WEFT_POSTHOG_LOGS_LEVEL` is `error`, `warn` (when unset) or `info`. Any other value of either stops the control plane as
  it starts, off or not. Standard error shows the same whatever they say.
- **Weft's own lines alone**, by the module that wrote them. A library's can hold what Weft gave it. Telemetry events go to
  product analytics already.
- **A line never waits.** It is put in a buffer of 1,024 lines, and dropped when that is full: the new one, since those
  that wait are the start of what went wrong. One loop sends them, at most 100 at once and at least every 5 seconds, one
  batch at a time, and cleans them there, not in the request that wrote them.
- **A batch is tried once.** One that PostHog does not take within 10 seconds is dropped: trying again would hold up the
  lines after it, and all of them are in the control plane's own log.
- **Dropped lines are counted and told of** on standard error, how many and why, at most once a minute. That line never
  leaves, or a PostHog that is down would make lines about itself. `specs/tla/LogsLeaving.tla` holds that each line is sent
  or told of, whatever PostHog does.
- What is in the buffer as the control plane stops is not sent.
