//! What a plan's subscription is discounted by at Stripe (a coupon, often through a promotion code such as
//! `EARLY25`), and what a month then costs: the list price less each discount still running, never below nothing.

use serde::{Deserialize, Serialize};

use crate::price::MonthlyPrice;
use crate::time::Timestamp;

/// One discount on a subscription, as Stripe holds its coupon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Discount {
    /// The coupon's name, when it has one: `Early 25 (80% off forever)`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Percent off, in hundredths of a percent, so 12.5% is 1250 and 80% is 8000.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent_off: Option<u32>,
    /// A fixed amount off each invoice, in cents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount_off: Option<u64>,
    /// The amount-off coupon's currency, lower case as Stripe writes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    /// `forever`, `once` or `repeating`.
    #[serde(default)]
    pub duration: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_in_months: Option<u64>,
    /// When the discount ends, for one that does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends_at: Option<Timestamp>,
}

impl Discount {
    /// Whether it still discounts an invoice at `now`.
    pub fn running_at(&self, now: Timestamp) -> bool {
        self.ends_at.is_none_or(|end| end > now)
    }

    /// The discount in words: `80% off forever`, `$2.00 off for 3 months`, `100% off once`.
    pub fn words(&self) -> String {
        let what = match (self.percent_off, self.amount_off) {
            (Some(percent), _) => format!("{}% off", percent_words(percent)),
            (None, Some(cents)) => {
                let currency = self.currency.as_deref().unwrap_or("usd").to_ascii_uppercase();
                format!("{} off", MonthlyPrice { cents, currency }.words())
            }
            (None, None) => "discount".to_owned(),
        };
        let how_long = match (self.duration.as_str(), self.duration_in_months) {
            ("forever", _) => " forever".to_owned(),
            ("once", _) => " once".to_owned(),
            ("repeating", Some(1)) => " for 1 month".to_owned(),
            ("repeating", Some(months)) => format!(" for {months} months"),
            _ => String::new(),
        };
        format!("{what}{how_long}")
    }
}

/// `80`, or `12.5` for a fractional percent.
fn percent_words(hundredths: u32) -> String {
    match (hundredths / 100, hundredths % 100) {
        (whole, 0) => whole.to_string(),
        (whole, rest) if rest % 10 == 0 => format!("{whole}.{}", rest / 10),
        (whole, rest) => format!("{whole}.{rest:02}"),
    }
}

/// The discounts still running at `now`.
pub fn running(discounts: &[Discount], now: Timestamp) -> Vec<Discount> {
    discounts.iter().filter(|d| d.running_at(now)).cloned().collect()
}

/// What a month costs at `list` once `discounts` are taken off, as Stripe takes them off an invoice: each percent
/// off its share of the amount left, rounded to the cent, then each amount off; never below nothing.
pub fn discounted(list: &MonthlyPrice, discounts: &[Discount]) -> MonthlyPrice {
    let mut left = list.cents;
    for d in discounts {
        if let Some(percent) = d.percent_off {
            let percent = u64::from(percent.min(10_000));
            let off = left.saturating_mul(percent).saturating_add(5_000) / 10_000;
            left = left.saturating_sub(off);
        }
    }
    for d in discounts {
        if d.percent_off.is_none()
            && let Some(amount) = d.amount_off
            && d.currency.as_deref().is_none_or(|c| c.eq_ignore_ascii_case(&list.currency))
        {
            left = left.saturating_sub(amount);
        }
    }
    MonthlyPrice { cents: left, currency: list.currency.clone() }
}

/// The discounts still running, in words, joined: `80% off forever`. Empty when there are none.
pub fn discount_words(discounts: &[Discount]) -> String {
    discounts.iter().map(Discount::words).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn price(cents: u64) -> MonthlyPrice {
        MonthlyPrice { cents, currency: "USD".to_owned() }
    }

    fn percent(percent: u32, duration: &str) -> Discount {
        Discount {
            name: None,
            percent_off: Some(percent),
            amount_off: None,
            currency: None,
            duration: duration.to_owned(),
            duration_in_months: None,
            ends_at: None,
        }
    }

    fn amount(cents: u64) -> Discount {
        Discount {
            percent_off: None,
            amount_off: Some(cents),
            currency: Some("usd".to_owned()),
            ..percent(0, "forever")
        }
    }

    #[test]
    fn undiscounted_prices_are_the_list_prices() {
        use crate::billing::monthly;
        assert_eq!(monthly(2), price(500));
        assert_eq!(monthly(3), price(800));
        assert_eq!(discounted(&monthly(2), &[]), price(500));
        assert_eq!(discounted(&monthly(3), &[]), price(800));
    }

    #[test]
    fn percent_off_forever_takes_its_share_of_base_and_extra_servers() {
        use crate::billing::monthly;
        let early = [percent(8_000, "forever")];
        assert_eq!(discounted(&monthly(1), &early), price(100), "EARLY25: $5.00 becomes $1.00");
        assert_eq!(discounted(&monthly(2), &early), price(100));
        assert_eq!(discounted(&monthly(3), &early), price(160), "EARLY25: $8.00 becomes $1.60");
        assert_eq!(discounted(&monthly(4), &early), price(220));
        let free = [percent(10_000, "forever")];
        assert_eq!(discounted(&monthly(2), &free), price(0));
        assert_eq!(discounted(&monthly(3), &free), price(0));
    }

    #[test]
    fn amount_off_is_taken_off_and_never_goes_below_nothing() {
        use crate::billing::monthly;
        assert_eq!(discounted(&monthly(2), &[amount(200)]), price(300));
        assert_eq!(discounted(&monthly(3), &[amount(200)]), price(600));
        assert_eq!(discounted(&monthly(2), &[amount(500)]), price(0));
        assert_eq!(discounted(&monthly(2), &[amount(900)]), price(0), "clamped at $0.00");
        let euros = Discount { currency: Some("eur".to_owned()), ..amount(200) };
        assert_eq!(discounted(&monthly(2), &[euros]), price(500), "an amount off in another currency");
    }

    #[test]
    fn stacked_discounts_take_percents_first_and_round_to_the_cent() {
        assert_eq!(discounted(&price(500), &[amount(100), percent(5_000, "forever")]), price(150));
        assert_eq!(discounted(&price(333), &[percent(5_000, "forever")]), price(166), "166.5 rounds up");
        assert_eq!(discounted(&price(100), &[percent(3_333, "forever")]), price(67));
    }

    #[test]
    fn a_discount_past_its_end_no_longer_runs() {
        let ended = Discount { ends_at: Some(Timestamp::from_millis(1_000)), ..percent(5_000, "repeating") };
        assert!(!ended.running_at(Timestamp::from_millis(1_000)));
        assert!(ended.running_at(Timestamp::from_millis(999)));
        assert!(percent(5_000, "forever").running_at(Timestamp::from_millis(u64::MAX)));
        assert_eq!(running(&[ended, percent(8_000, "forever")], Timestamp::from_millis(2_000)).len(), 1);
    }

    #[test]
    fn says_each_discount_in_words() {
        assert_eq!(percent(8_000, "forever").words(), "80% off forever");
        assert_eq!(percent(10_000, "forever").words(), "100% off forever");
        assert_eq!(percent(1_250, "once").words(), "12.5% off once");
        let repeating = Discount { duration_in_months: Some(3), ..percent(5_000, "repeating") };
        assert_eq!(repeating.words(), "50% off for 3 months");
        assert_eq!(amount(200).words(), "$2.00 off forever");
        assert_eq!(
            discount_words(&[percent(8_000, "forever"), amount(100)]),
            "80% off forever, $1.00 off forever"
        );
        assert_eq!(discount_words(&[]), "");
        let kept = serde_json::to_string(&percent(8_000, "forever")).unwrap();
        assert_eq!(kept, r#"{"percent_off":8000,"duration":"forever"}"#);
        assert_eq!(serde_json::from_str::<Discount>(&kept).unwrap(), percent(8_000, "forever"));
    }
}
