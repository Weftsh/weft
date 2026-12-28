// Outbound Standard Webhooks on the wire (decision 0209). A signing secret is only on create and rotate.
// Kept apart from `types.ts` so each file holds one part of the API.

/** `WebhookView`: one endpoint. The signing secret is not here. */
export interface WebhookView {
  readonly id: string;
  readonly url: string;
  readonly events: readonly string[];
  readonly enabled: boolean;
  readonly created_at: number;
  readonly updated_at: number;
  /** When the last event was left out as too many deliveries waited; absent when none was in the last 7 days. */
  readonly left_out_at?: number;
}

/** `WebhookCreated`: an endpoint just named. `secret` is the plaintext `whsec_…`, shown only in this answer. */
export interface WebhookCreated extends Omit<WebhookView, "left_out_at"> {
  readonly secret: string;
}

/** `WebhookSecretRotated`: a signing secret just replaced. The previous secret stops working. */
export interface WebhookSecretRotated {
  readonly id: string;
  readonly secret: string;
}

/** `WebhookDeleted`: an endpoint removed. */
export interface WebhookDeleted {
  readonly id: string;
  readonly deleted: boolean;
}

/** `WebhookDeliveryView`: one queued or finished delivery. */
export interface WebhookDeliveryView {
  readonly id: number;
  readonly event: string;
  readonly msg_id: string;
  /** `pending`, `delivering`, `succeeded`, `failed` or `gave_up`. */
  readonly status: string;
  readonly tries: number;
  readonly last_status_code?: number;
  readonly last_error?: string;
  readonly created_at: number;
  readonly delivered_at?: number;
  readonly due: number;
}

/** `WebhookTested`: a test delivery just queued. */
export interface WebhookTested {
  readonly id: string;
  readonly delivery: number;
  readonly event: string;
}

/** What the API answers for a team's outbound webhooks. */
export interface WebhookAnswers {
  "webhooks.list": readonly WebhookView[];
  "webhooks.create": WebhookCreated;
  "webhooks.show": WebhookView;
  "webhooks.update": WebhookView;
  "webhooks.delete": WebhookDeleted;
  "webhooks.rotate": WebhookSecretRotated;
  "webhooks.test": WebhookTested;
  "webhooks.deliveries": readonly WebhookDeliveryView[];
}
