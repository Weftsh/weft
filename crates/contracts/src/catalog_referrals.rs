//! Referral operations (decision 0198), listed in `OPERATIONS`.

use crate::effect::Effect;
use crate::operations::{Guard, Method, Operation};

pub(crate) const SHOW: Operation = Operation {
    id: "referrals.show",
    guard: Guard::Team,
    method: Method::Get,
    path: "/v1/referrals",
    cli: &["referrals"],
    mcp_tool: "show_referrals",
    title: "Show your referrals",
    effect: Effect::READS,
    summary: "Show this member's referral link, how many people signed up with it, how many converted to a paid \
              plan, and how many free months they have earned",
    inputs: &[],
};

pub(crate) const COPIED: Operation = Operation {
    id: "referrals.copied",
    guard: Guard::Team,
    method: Method::Post,
    path: "/v1/referrals/copied",
    cli: &["referrals", "copied"],
    mcp_tool: "copied_referral_link",
    title: "Record a copied referral link",
    effect: Effect::ADDS.every_time(),
    summary: "Record that this member copied their referral link (analytics)",
    inputs: &[],
};
