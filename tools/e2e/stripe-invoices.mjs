// What the Stripe stand-in (stripe.mjs) sells, and the invoices of what was paid for it at its checkout page.

export const PROMOS = [
  { id: "promo_forever_100", code: "ADMINREMIX", active: true, coupon: { id: "c_forever_100", valid: true, percent_off: 100, duration: "forever" } },
  { id: "promo_once_100", code: "FIRSTMONTH", active: true, coupon: { id: "c_once_100", valid: true, percent_off: 100, duration: "once" } },
  { id: "promo_early25", code: "EARLY25", active: true, coupon: { id: "oOtLgvyz", name: "Early 25 (80% off forever)", valid: true, percent_off: 80, duration: "forever" } },
  { id: "promo_two_off", code: "TWOOFF", active: true, coupon: { id: "c_two_off", valid: true, amount_off: 200, currency: "usd", percent_off: null, duration: "forever" } },
];
export const PRICE = {
  id: "price_weft_plan", object: "price", currency: "usd", billing_scheme: "tiered", tiers_mode: "graduated",
  recurring: { interval: "month", interval_count: 1, usage_type: "licensed" },
  tiers: [{ up_to: 2, flat_amount: 500, unit_amount: 0 }, { up_to: null, flat_amount: null, unit_amount: 300 }],
};

/** What one month of `quantity` servers costs, in cents, by the price's tiers. */
export const monthly = (quantity) => 500 + 300 * Math.max(0, quantity - 2);

/** Every invoice, newest first, as Stripe lists them. */
export const invoices = [];

/** The invoice of a subscription's first month, paid at `at`, and kept. */
export function paidInvoice(id, at, subscription, promo) {
  const { percent_off, duration } = promo?.coupon ?? {};
  const invoice = {
    id, object: "invoice", customer: subscription.customer, status: "paid", currency: "usd", created: at,
    amount_paid: percent_off === 100 && duration === "forever" ? 0 : monthly(subscription.items.data[0].quantity),
    status_transitions: { finalized_at: at, marked_uncollectible_at: null, paid_at: at, voided_at: null },
    parent: { type: "subscription_details", quote_details: null,
      subscription_details: { subscription: subscription.id, metadata: subscription.metadata } },
  };
  invoices.unshift(invoice);
  return invoice;
}
