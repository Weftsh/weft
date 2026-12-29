//! The hosted plan's operations (decision 0087): a person's, never an agent's, listed in `OPERATIONS`.

use crate::effect::Effect;
use crate::operations::{Guard, Input, Method, Operation};

pub(crate) const SHOW: Operation = Operation {
    id: "billing.show",
    guard: Guard::Team,
    method: Method::Get,
    path: "/v1/billing",
    cli: &["billing"],
    mcp_tool: "show_billing",
    title: "Show the plan and billing",
    effect: Effect::READS,
    summary: "Show the team's plan: whether this control plane bills, where the plan stands, the servers it counts, \
              what a month costs, and whether the team may deploy now",
    inputs: &[],
};

pub(crate) const CHECKOUT: Operation = Operation {
    id: "billing.checkout",
    guard: Guard::Team,
    method: Method::Post,
    path: "/v1/billing/checkout",
    cli: &["billing", "checkout"],
    mcp_tool: "start_checkout",
    title: "Get a link to pay for the plan",
    effect: Effect::ADDS.outside(),
    summary: "Get a Stripe Checkout link to pay for the plan at: $5 a month with 2 servers, $3 for each after, \
              prorated. Asked again, the same link; with a promotion code, a new one, and the link before closes",
    inputs: &[Input {
        name: "promo_code",
        summary: "Optional Stripe promotion code; only a 100% off forever code skips collecting a card",
        required: false,
        flag: false,
    }],
};

pub(crate) const PORTAL: Operation = Operation {
    id: "billing.portal",
    guard: Guard::Team,
    method: Method::Post,
    path: "/v1/billing/portal",
    cli: &["billing", "portal"],
    mcp_tool: "open_billing_portal",
    title: "Get a link to the billing portal",
    effect: Effect::LINKS.every_time().outside(),
    summary: "Get a link to Stripe's billing portal, where the card is changed, invoices read and the plan \
              cancelled",
    inputs: &[],
};
