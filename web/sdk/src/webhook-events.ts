// Generated from weft_domain::WebhookEventType: do not edit. After changing an event, run
// `WEFT_WRITE=1 cargo nextest run -p weft-contracts typescript` (a test fails until you do).

/** The events a webhook may ask for (`WebhookEventType::OFFERED`). */
export const WEBHOOK_EVENTS = [
  "deploy.started",
  "deploy.succeeded",
  "deploy.failed",
  "server.offline",
  "server.hygiene_alert",
] as const;
