// Generated from weft_contracts::OPERATIONS (webhooks.*): do not edit. After changing an operation, run
// `WEFT_WRITE=1 cargo nextest run -p weft-contracts typescript` (a test fails until you do).

import type { Method, OperationSpec } from "./operations.ts";

/** The events a webhook may ask for (`WebhookEventType::OFFERED`). */
export const WEBHOOK_EVENTS = [
  "deploy.started",
  "deploy.succeeded",
  "deploy.failed",
  "server.offline",
  "server.hygiene_alert",
] as const;

/** What each webhook operation takes. */
export interface WebhookInputs {
  "webhooks.list": Record<string, never>;
  "webhooks.create": { url: string; events: string };
  "webhooks.show": { id: string };
  "webhooks.update": { id: string; url?: string; events?: string; enabled?: string };
  "webhooks.delete": { id: string };
  "webhooks.rotate": { id: string };
  "webhooks.test": { id: string; event?: string };
  "webhooks.deliveries": { id: string };
}

export const WEBHOOK_ROUTES: {
  readonly [Id in keyof WebhookInputs]: readonly [Method, string, ...string[]];
} = {
  "webhooks.list": ["GET", "/v1/hooks"],
  "webhooks.create": ["POST", "/v1/hooks", "url", "events"],
  "webhooks.show": ["GET", "/v1/hooks/{id}"],
  "webhooks.update": ["PUT", "/v1/hooks/{id}", "url?", "events?", "enabled?"],
  "webhooks.delete": ["DELETE", "/v1/hooks/{id}"],
  "webhooks.rotate": ["POST", "/v1/hooks/{id}/rotate"],
  "webhooks.test": ["POST", "/v1/hooks/{id}/test", "event?"],
  "webhooks.deliveries": ["GET", "/v1/hooks/{id}/deliveries"],
};

export const WEBHOOK_OPERATIONS: { readonly [Id in keyof WebhookInputs]: OperationSpec } = {
  "webhooks.list": { id: "webhooks.list", method: "GET", path: "/v1/hooks", does: "reads", summary: "List the team's outbound webhooks: each HTTPS address and the events it receives. The signing secret is not in this list", inputs: [] },
  "webhooks.create": { id: "webhooks.create", method: "POST", path: "/v1/hooks", does: "opens", summary: "Name an HTTPS address that receives Standard Webhooks when a deploy starts or ends, or a server goes offline or needs attention. The signing secret is shown once, in this answer", inputs: [{ name: "url", summary: "The HTTPS address to POST events to, with no username or password and not a private or local address", required: true, flag: false }, { name: "events", summary: "Event types, separated by commas: deploy.started, deploy.succeeded, deploy.failed, server.offline, server.hygiene_alert", required: true, flag: false }] },
  "webhooks.show": { id: "webhooks.show", method: "GET", path: "/v1/hooks/{id}", does: "reads", summary: "Show one outbound webhook. The signing secret is not in this answer", inputs: [{ name: "id", summary: "The webhook's id, from `weft webhooks`", required: true, flag: false }] },
  "webhooks.update": { id: "webhooks.update", method: "PUT", path: "/v1/hooks/{id}", does: "overwrites", summary: "Change an outbound webhook's address, the events it receives, or whether it is on. A field left out stays as it is", inputs: [{ name: "id", summary: "The webhook's id, from `weft webhooks`", required: true, flag: false }, { name: "url", summary: "The HTTPS address to POST events to, with no username or password and not a private or local address", required: false, flag: false }, { name: "events", summary: "Event types, separated by commas, replacing the ones it receives", required: false, flag: false }, { name: "enabled", summary: "Whether the webhook receives events: on or off", required: false, flag: false }] },
  "webhooks.delete": { id: "webhooks.delete", method: "DELETE", path: "/v1/hooks/{id}", does: "overwrites", summary: "Remove an outbound webhook. Deliveries already queued are not sent", inputs: [{ name: "id", summary: "The webhook's id, from `weft webhooks`", required: true, flag: false }] },
  "webhooks.rotate": { id: "webhooks.rotate", method: "POST", path: "/v1/hooks/{id}/rotate", does: "overwrites", summary: "Replace an outbound webhook's signing secret. The new secret is shown once, and the previous one stops working", inputs: [{ name: "id", summary: "The webhook's id, from `weft webhooks`", required: true, flag: false }] },
  "webhooks.test": { id: "webhooks.test", method: "POST", path: "/v1/hooks/{id}/test", does: "adds", summary: "Queue a test delivery to an outbound webhook. It is of the first event the webhook asked for when none is named", inputs: [{ name: "id", summary: "The webhook's id, from `weft webhooks`", required: true, flag: false }, { name: "event", summary: "The event to send; the first the webhook asked for when left out", required: false, flag: false }] },
  "webhooks.deliveries": { id: "webhooks.deliveries", method: "GET", path: "/v1/hooks/{id}/deliveries", does: "reads", summary: "List an outbound webhook's recent deliveries, newest first: the event, whether it was sent, and the last error", inputs: [{ name: "id", summary: "The webhook's id, from `weft webhooks`", required: true, flag: false }] },
};
