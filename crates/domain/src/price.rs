//! What a server costs a month at its provider, and what an account's limit comes to (decision 0073).

/// A monthly price in a currency's smallest unit (cents), as the provider gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonthlyPrice {
    pub cents: u64,
    /// An ISO 4217 code, upper case: `USD`, `EUR`.
    pub currency: String,
}

impl MonthlyPrice {
    /// A price written as a decimal (`24`, `24.0`, `4.5101000000`), rounded to the nearest cent, half up: what
    /// providers' APIs answer. `None` for anything else, or a currency that is not three letters.
    pub fn from_decimal(amount: &str, currency: &str) -> Option<Self> {
        let currency = currency.trim();
        if currency.len() != 3 || !currency.bytes().all(|b| b.is_ascii_alphabetic()) {
            return None;
        }
        let (whole, fraction) = amount.trim().split_once('.').unwrap_or((amount.trim(), ""));
        if whole.is_empty()
            || !whole.bytes().all(|b| b.is_ascii_digit())
            || !fraction.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let digit = |i: usize| u64::from(fraction.as_bytes().get(i).map_or(0, |b| b - b'0'));
        let rounded = u64::from(digit(2) >= 5);
        let cents =
            whole.parse::<u64>().ok()?.checked_mul(100)?.checked_add(digit(0) * 10 + digit(1) + rounded)?;
        Some(Self { cents, currency: currency.to_ascii_uppercase() })
    }

    /// What `count` servers at this price cost a month.
    pub fn times(&self, count: u32) -> Self {
        Self { cents: self.cents.saturating_mul(u64::from(count)), currency: self.currency.clone() }
    }

    /// The two together; `None` for two currencies, which have no sum.
    pub fn plus(&self, other: &Self) -> Option<Self> {
        (self.currency == other.currency)
            .then(|| Self { cents: self.cents.saturating_add(other.cents), currency: self.currency.clone() })
    }

    /// As people write it: `$24.00`, `€4.51`, `£5.00`, or `4.51 CHF` for a currency without a sign of its own here.
    pub fn words(&self) -> String {
        let amount = format!("{}.{:02}", self.cents / 100, self.cents % 100);
        match self.currency.as_str() {
            "USD" => format!("${amount}"),
            "EUR" => format!("€{amount}"),
            "GBP" => format!("£{amount}"),
            other => format!("{amount} {other}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn price(amount: &str, currency: &str) -> Option<String> {
        MonthlyPrice::from_decimal(amount, currency).map(|p| p.words())
    }

    #[test]
    fn reads_prices_as_providers_write_them() {
        assert_eq!(price("24", "USD").as_deref(), Some("$24.00"));
        assert_eq!(price("24.0", "usd").as_deref(), Some("$24.00"));
        assert_eq!(price("4.5101000000", "EUR").as_deref(), Some("€4.51"));
        assert_eq!(price("3.775", "EUR").as_deref(), Some("€3.78"));
        assert_eq!(price("0.5", "GBP").as_deref(), Some("£0.50"));
        assert_eq!(price("6.99", "CHF").as_deref(), Some("6.99 CHF"));
    }

    #[test]
    fn refuses_what_is_not_a_price() {
        for (amount, currency) in
            [("", "USD"), ("-4", "USD"), ("4,51", "EUR"), ("1e3", "USD"), ("4", "EURO"), ("4", "")]
        {
            assert_eq!(price(amount, currency), None, "{amount} {currency}");
        }
    }

    #[test]
    fn says_what_a_limit_comes_to() {
        let each = MonthlyPrice::from_decimal("4.51", "EUR").unwrap();
        assert_eq!(each.times(5).words(), "€22.55");
        assert_eq!(each.times(0).words(), "€0.00");
    }
}
