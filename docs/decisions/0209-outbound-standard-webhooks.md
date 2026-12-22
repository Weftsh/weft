# 0209: Outbound Standard Webhooks for team lifecycle events

Date: 2026-12-21. Status: accepted. How the outbox is worked, what is bounded and which events are sent yet:
decision 0236.

## Question

Teams wire Slack, n8n, CI and custom receivers to learn when a deploy starts or fails, a server goes offline, disk
hygiene fires, or a backup completes. How does Weft deliver those events over HTTP without inventing a private
signing scheme, without becoming an SSRF trampoline, and without logging signing secrets?

## Decision

- **Standard Webhooks.** Every delivery follows
  [Standard Webhooks](https://github.com/standard-webhooks/standard-webhooks): headers `webhook-id`,
  `webhook-timestamp`, and `webhook-signature` (`v1,<base64>` HMAC-SHA256 of
  `{msg_id}.{timestamp}.{body}`); signing secrets are `whsec_` plus standard base64 of 24–64 random bytes.
  The signed body is the exact bytes POSTed (minified JSON). Asymmetric (`v2a`) is not offered yet.
- **Team subscriptions.** A team names HTTPS endpoints, each with a set of event types and an enable toggle.
  CRUD is on the contract (`webhooks.*`), so API, CLI, MCP and the dashboard stay in lockstep. The signing
  secret is shown once on create and once on rotate, sealed at rest under the control plane's secret key
  (context `team/<id>/webhook/<endpoint>`), never logged or put in Debug output, and re-sealed when the
  secret key rotates (`SealedKind::WebhookSecrets`).
- **Event registry.** Extensible types: `deploy.started`, `deploy.succeeded`, `deploy.failed`,
  `server.offline`, `server.hygiene_alert`, `backup.completed`. Payloads are thin JSON
  `{ "type", "timestamp", "data" }` with identifiers the team already knows. Emitters call one application
  entry (`Webhooks::emit`); unknown future types need a registry line before they can be subscribed.
- **Outbox with leases.** Matching enabled subscriptions get a delivery row due immediately, claimed under a
  skipped-row lease (as alerts and background jobs). Failed POSTs retry with exponential backoff (1, 2, 4 …
  minutes, capped at an hour) and give up after a day. Recent deliveries (status, HTTP code, error, times)
  stay inspectable per endpoint so people can debug receivers.
- **SSRF.** Endpoint URLs must be `https`, with no userinfo. At create/update the host must not be a private
  IP literal; at send time the name is resolved once and only public addresses are connected (same public-only
  connector as remote image fetches). Private, loopback, link-local, CGNAT and documentation space are
  refused. Delivery times out in ten seconds; redirects are not followed.
- **Test delivery.** `webhooks.test` enqueues one event (default `deploy.succeeded`) against that endpoint so
  a receiver can be checked without waiting for a real lifecycle change. `backup.completed` is in the
  registry for receivers and tests; a first-class backup product is not part of this decision.

## Why

- Standard Webhooks is what Slack-style and Svix-style receivers already verify; Weft is open-code /
  source-available (`FSL-1.1-ALv2`) and should not invent a parallel scheme.
- Sealing and a one-time reveal match how storage secrets and app keys are handled: a copy of the database
  without `WEFT_SECRET_KEY` is useless, and logs never hold the secret.
- The alerts outbox already proved leases + backoff across control planes; webhook deliveries reuse that
  shape so "at least once, not forever" holds the same way.
- Public-only connect is the same SSRF bar as `/_vercel/image` and uptime probes (decision 0026 / 0055).

## Consequences

- Migration `0090_webhooks.sql`, port `WebhookStore`, poster behind the fetch adapter's public-only client,
  a control-plane loop every half minute, team dashboard tab "Webhooks", and changelog under Unreleased.
- Decision 0100's "no chat webhooks yet" is superseded for HTTPS Standard Webhooks; email alerts stay as they
  are.
