//! `WEFT_STRIPE_SECRET_KEY`, `WEFT_STRIPE_WEBHOOK_SECRET`, `WEFT_STRIPE_PRICE` and `WEFT_STRIPE_API` (decision
//! 0087): the operator's Stripe, all three of its settings or none. The key and the webhook secret are never
//! printed, and an error names the setting, never its value.

use crate::config::{ConfigError, api_url};

/// The operator's Stripe: billing is on.
#[derive(Clone, PartialEq, Eq)]
pub struct StripeSettings {
    pub secret_key: String,
    /// What Stripe signs its webhook's deliveries with (`whsec_...`).
    pub webhook_secret: String,
    /// The plan's price (`price_...`).
    pub price: String,
    /// `https://api.stripe.com`, unless `WEFT_STRIPE_API` names another (the stand-in in `tools/e2e/stripe.mjs`).
    pub api: String,
}

impl std::fmt::Debug for StripeSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StripeSettings")
            .field("price", &self.price)
            .field("api", &self.api)
            .finish_non_exhaustive()
    }
}

pub(crate) const STRIPE_API: &str = "https://api.stripe.com";

/// The operator's Stripe, when all three are set; `None` when none is.
pub(crate) fn stripe(get: &impl Fn(&str) -> Option<String>) -> Result<Option<StripeSettings>, ConfigError> {
    let read = |name: &str| get(name).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
    let (secret_key, webhook_secret, price) =
        match (read("WEFT_STRIPE_SECRET_KEY"), read("WEFT_STRIPE_WEBHOOK_SECRET"), read("WEFT_STRIPE_PRICE"))
        {
            (Some(key), Some(webhook), Some(price)) => (key, webhook, price),
            (None, None, None) => return Ok(None),
            _ => return Err(ConfigError::HalfStripe),
        };
    if !(secret_key.starts_with("sk_") || secret_key.starts_with("rk_")) {
        return Err(ConfigError::BadStripe(
            "WEFT_STRIPE_SECRET_KEY",
            "a secret key (sk_...) or a restricted one (rk_...)",
        ));
    }
    if !webhook_secret.starts_with("whsec_") {
        return Err(ConfigError::BadStripe(
            "WEFT_STRIPE_WEBHOOK_SECRET",
            "a webhook's signing secret (whsec_...)",
        ));
    }
    if !price.starts_with("price_") {
        return Err(ConfigError::BadStripe("WEFT_STRIPE_PRICE", "a price's id (price_...)"));
    }
    let api = api_url(get, "WEFT_STRIPE_API")?.unwrap_or_else(|| STRIPE_API.to_owned());
    Ok(Some(StripeSettings { secret_key, webhook_secret, price, api }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        let pairs = pairs.to_vec();
        move |key| pairs.iter().find(|(k, _)| *k == key).map(|(_, v)| (*v).to_owned())
    }

    const ALL: [(&str, &str); 3] = [
        ("WEFT_STRIPE_SECRET_KEY", "sk_test_stand_in"),
        ("WEFT_STRIPE_WEBHOOK_SECRET", "whsec_stand_in"),
        ("WEFT_STRIPE_PRICE", "price_weft_plan"),
    ];

    #[test]
    fn bills_with_all_three_and_not_at_all_with_none() {
        let on = stripe(&env(&ALL)).unwrap().unwrap();
        assert_eq!((on.price.as_str(), on.api.as_str()), ("price_weft_plan", STRIPE_API));
        assert_eq!(stripe(&env(&[])), Ok(None));
        let mut elsewhere = ALL.to_vec();
        elsewhere.push(("WEFT_STRIPE_API", "http://127.0.0.1:4704/"));
        assert_eq!(stripe(&env(&elsewhere)).unwrap().unwrap().api, "http://127.0.0.1:4704");
    }

    #[test]
    fn refuses_some_of_them_or_one_that_is_not_what_it_says() {
        for missing in 0..3 {
            let some: Vec<_> =
                ALL.iter().enumerate().filter(|(i, _)| *i != missing).map(|(_, p)| *p).collect();
            assert_eq!(stripe(&env(&some)), Err(ConfigError::HalfStripe));
        }
        let swapped = [
            ("WEFT_STRIPE_SECRET_KEY", "whsec_stand_in"),
            ("WEFT_STRIPE_WEBHOOK_SECRET", "sk_test_stand_in"),
            ALL[2],
        ];
        let refused = stripe(&env(&swapped)).unwrap_err().to_string();
        assert!(refused.starts_with("WEFT_STRIPE_SECRET_KEY must be"), "{refused}");
        assert!(
            !refused.contains("whsec_stand_in") && !refused.contains("sk_test"),
            "never its value: {refused}"
        );
    }

    #[test]
    fn never_shows_the_key_or_the_webhook_secret() {
        let shown = format!("{:?}", stripe(&env(&ALL)).unwrap().unwrap());
        assert!(!shown.contains("sk_test_stand_in") && !shown.contains("whsec_stand_in"), "{shown}");
        assert!(shown.contains("price_weft_plan"), "{shown}");
    }
}
