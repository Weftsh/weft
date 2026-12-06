// The hosted plan on the wire (decision 0087). Kept apart from `types.ts` so each file holds one part of the API.

/** `BillingView`: where the team's plan stands, as `weft billing` shows it. */
export interface BillingView {
  /** False on a control plane that does not bill, as every self-hosted one: then nothing else is set. */
  readonly bills: boolean;
  /** In a line: `on: 1 server, $5.00 a month`. */
  readonly says: string;
  readonly standing?: "none" | "incomplete" | "active" | "past_due" | "lapsed";
  /** The team's connected servers: what the plan's quantity follows. */
  readonly servers: number;
  /** What a month costs at that count, in cents. */
  readonly monthly_cents?: number;
  readonly currency?: string;
  /** When the period paid for ends, and the plan renews or ends with it. */
  readonly period_end?: number;
  readonly ends_at_period_end?: boolean;
  /** Whether a new deploy goes ahead now, and why not when it does not. */
  readonly may_deploy: boolean;
  readonly why_not?: string;
}

/** `CheckoutLink`: a Stripe Checkout link to pay at, or that the plan is on already. */
export interface CheckoutLink {
  readonly url?: string;
  readonly on?: boolean;
}

/** `PortalLink`: Stripe's customer portal, where the card is changed, invoices read and the plan cancelled. */
export interface PortalLink {
  readonly url: string;
}
