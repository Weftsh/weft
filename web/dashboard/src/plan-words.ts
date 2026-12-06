// What the Plan tab says of the team's plan (decision 0087): the line `weft billing` prints, with the command the
// CLI would run next left to the tab's button, and a refusal that waits for the plan told apart from the rest.

import type { BillingView } from "@weft/sdk";

/** What the API ends a line or a refusal with when paying is the way on, as the CLI runs it. */
const CHECKOUT = " (weft billing checkout)";

/** What the plan costs, as `weft billing checkout --help` says it. */
export const PRICE = "$5 a month with 2 servers, $3 for each after, prorated by Stripe.";

/** Whether a refusal waits for the team's plan, so the dashboard links it to the Plan tab. */
export function waitsForPlan(text: string): boolean {
  return text.endsWith(CHECKOUT);
}

/** `text` without the command the CLI would run next. */
export function withoutCommand(text: string): string {
  return waitsForPlan(text) ? text.slice(0, -CHECKOUT.length) : text;
}

/** `says` as a heading: "On: 1 server, $5.00 a month". */
export function headline(says: string): string {
  const line = withoutCommand(says);
  return line.charAt(0).toUpperCase() + line.slice(1);
}

/** The one thing to do next, at Stripe: pay while the plan is off, or manage it while it is on. */
export function next(view: BillingView): "checkout" | "portal" {
  return view.standing === "active" || view.standing === "past_due" ? "portal" : "checkout";
}

/** Under the heading: the servers the plan counts and when it renews or ends, or what it costs while it is off. */
export function details(view: BillingView, timeZone?: string): string {
  if (next(view) === "checkout") return PRICE;
  const servers = view.servers === 1 ? "1 server connected" : `${view.servers} servers connected`;
  if (view.period_end === undefined) return servers;
  const day = new Date(view.period_end).toLocaleDateString("en", {
    dateStyle: "long",
    timeZone,
  });
  return `${servers} · ${view.ends_at_period_end ? "ends" : "renews"} ${day}`;
}
