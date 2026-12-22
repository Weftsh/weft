//! `weft billing` (decision 0087): where the team's plan stands, a link to pay for it, and a link to Stripe's portal
//! for the card, invoices and cancelling.

use clap::{Args, Subcommand};
use weft_contracts::{ApiError, BillingView, CheckoutLink, PortalLink};
use weft_domain::{MonthlyPrice, Timestamp};

use crate::Done;
use crate::client::Client;

/// `weft billing`: shows the team's plan, or makes a link to pay for it or to manage it.
#[derive(Debug, Args)]
pub struct BillingArgs {
    #[command(subcommand)]
    pub command: Option<BillingCommand>,
}

#[derive(Debug, Clone, Subcommand)]
pub enum BillingCommand {
    /// A link to pay for the plan at Stripe: $5 a month with 2 servers, $3 for each after, prorated
    Checkout {
        /// A Stripe promotion code to start the plan with. The link given before stops working, so a team never pays
        /// at two
        #[arg(long)]
        promo_code: Option<String>,
    },
    /// A link to Stripe's portal, where the card is changed, invoices are read and the plan is cancelled
    Portal,
}

/// What `weft billing` did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BillingDone {
    Shown(BillingView),
    Checkout(CheckoutLink),
    Portal(PortalLink),
}

pub(crate) fn execute(client: &Client, command: Option<BillingCommand>) -> Result<Done, ApiError> {
    let done = match command {
        None => BillingDone::Shown(client.get("/v1/billing")?),
        Some(BillingCommand::Checkout { promo_code }) => {
            let asked = match promo_code {
                Some(code) => serde_json::json!({ "promo_code": code }),
                None => serde_json::json!({}),
            };
            BillingDone::Checkout(client.post("/v1/billing/checkout", &asked)?)
        }
        Some(BillingCommand::Portal) => {
            BillingDone::Portal(client.post("/v1/billing/portal", &serde_json::json!({}))?)
        }
    };
    Ok(Done::Billing(done))
}

pub(crate) fn json(done: &BillingDone) -> serde_json::Result<String> {
    match done {
        BillingDone::Shown(view) => serde_json::to_string_pretty(view),
        BillingDone::Checkout(link) => serde_json::to_string_pretty(link),
        BillingDone::Portal(link) => serde_json::to_string_pretty(link),
    }
}

pub(crate) fn text(done: &BillingDone) -> String {
    match done {
        BillingDone::Shown(view) => shown(view),
        BillingDone::Checkout(CheckoutLink { url: Some(url), .. }) => {
            format!(
                "Pay for the plan here: {url}\nIt is on as soon as Stripe takes the card; `weft billing` says so."
            )
        }
        BillingDone::Checkout(CheckoutLink { url: None, .. }) => {
            "The plan is on already: its checkout was paid. `weft billing portal` manages it.".to_owned()
        }
        BillingDone::Portal(PortalLink { url }) => {
            format!("Change the card, read invoices or cancel here: {url}")
        }
    }
}

fn shown(view: &BillingView) -> String {
    let mut lines = vec![format!("Plan: {}", view.says)];
    if !view.bills {
        return lines.remove(0);
    }
    if let (Some(cents), Some(currency)) = (view.monthly_cents, &view.currency) {
        let price = MonthlyPrice { cents, currency: currency.clone() };
        lines.push(format!("Servers: {} connected, {} a month at that count", view.servers, price.words()));
    }
    if let Some(end) = view.period_end {
        let word = if view.ends_at_period_end { "Ends" } else { "Renews" };
        let at = Timestamp::from_millis(end).iso8601();
        lines.push(format!("{word}: {}", at.split('T').next().unwrap_or(&at)));
    }
    lines.push(match &view.why_not {
        Some(why) => format!("Deploys: waiting. {why}"),
        None => "Deploys: go ahead".to_owned(),
    });
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(standing: &str, says: &str, why_not: Option<&str>) -> BillingView {
        BillingView {
            bills: true,
            says: says.to_owned(),
            standing: Some(standing.to_owned()),
            servers: 3,
            monthly_cents: Some(800),
            currency: Some("USD".to_owned()),
            period_end: Some(0),
            ends_at_period_end: false,
            may_deploy: why_not.is_none(),
            why_not: why_not.map(Into::into),
        }
    }

    #[test]
    fn says_where_the_plan_stands_what_it_costs_and_whether_deploys_go_ahead() {
        let on = text(&BillingDone::Shown(view("active", "on: 3 servers, $8.00 a month", None)));
        assert_eq!(
            on,
            "Plan: on: 3 servers, $8.00 a month\nServers: 3 connected, $8.00 a month at that count\nRenews: \
             1970-01-01\nDeploys: go ahead"
        );
        let why = "Your plan has lapsed: new deploys and servers wait for a card (weft billing checkout)";
        let lapsed = text(&BillingDone::Shown(view("lapsed", "lapsed", Some(why))));
        assert!(lapsed.ends_with(&format!("Deploys: waiting. {why}")), "{lapsed}");
    }

    #[test]
    fn a_control_plane_that_does_not_bill_says_so_in_a_line() {
        let off = BillingView {
            bills: false,
            says: "this control plane does not bill".to_owned(),
            standing: None,
            servers: 0,
            monthly_cents: None,
            currency: None,
            period_end: None,
            ends_at_period_end: false,
            may_deploy: true,
            why_not: None,
        };
        assert_eq!(text(&BillingDone::Shown(off)), "Plan: this control plane does not bill");
    }

    #[test]
    fn gives_the_link_to_pay_at_or_says_the_plan_is_on() {
        let pay = CheckoutLink { url: Some("https://checkout.stripe.com/c/pay/cs_1".into()), on: false };
        assert!(
            text(&BillingDone::Checkout(pay))
                .starts_with("Pay for the plan here: https://checkout.stripe.com/")
        );
        let on = text(&BillingDone::Checkout(CheckoutLink { url: None, on: true }));
        assert!(on.starts_with("The plan is on already"), "{on}");
    }
}
