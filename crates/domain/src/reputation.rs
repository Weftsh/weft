//! Reputation checks on new apps (decision 0089): a name that reads like a brand's sign-in page, refused as a project
//! is made on a control plane open to sign-up; what a listing of an app's address says; and when an address is due
//! to be asked about again.

use std::time::Duration;

use crate::time::Timestamp;

/// Brands phishing pages copy, as they appear in a name, and as they are written.
const BRANDS: &[(&str, &str)] = &[
    ("paypal", "PayPal"),
    ("apple", "Apple"),
    ("appleid", "Apple"),
    ("icloud", "iCloud"),
    ("microsoft", "Microsoft"),
    ("office365", "Office 365"),
    ("outlook", "Outlook"),
    ("google", "Google"),
    ("gmail", "Gmail"),
    ("netflix", "Netflix"),
    ("amazon", "Amazon"),
    ("facebook", "Facebook"),
    ("instagram", "Instagram"),
    ("whatsapp", "WhatsApp"),
    ("coinbase", "Coinbase"),
    ("binance", "Binance"),
    ("metamask", "MetaMask"),
    ("chase", "Chase"),
    ("wellsfargo", "Wells Fargo"),
    ("bankofamerica", "Bank of America"),
    ("citibank", "Citibank"),
    ("hsbc", "HSBC"),
    ("barclays", "Barclays"),
    ("santander", "Santander"),
    ("dhl", "DHL"),
    ("fedex", "FedEx"),
    ("usps", "USPS"),
    ("royalmail", "Royal Mail"),
    ("docusign", "DocuSign"),
    ("dropbox", "Dropbox"),
    ("adobe", "Adobe"),
    ("linkedin", "LinkedIn"),
    ("github", "GitHub"),
    ("steam", "Steam"),
];

/// Words a sign-in page lures with.
const LURES: &[&str] = &[
    "login",
    "signin",
    "logon",
    "verify",
    "verification",
    "secure",
    "security",
    "account",
    "wallet",
    "recovery",
    "recover",
    "unlock",
    "password",
    "billing",
    "auth",
    "validate",
    "confirm",
    "update",
];

/// The brand a project's name reads as the sign-in page of, when it does: a brand and a lure word among its words
/// (`paypal-login`, `secure-chase-account`), or run together in one (`paypallogin`). A brand alone
/// (`paypal-checkout-demo`) or a lure word alone (`login-page`) reads as nothing.
pub fn reads_like_a_sign_in(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    let words: Vec<&str> = lower.split('-').filter(|w| !w.is_empty()).collect();
    let lured = words.iter().any(|word| LURES.contains(word));
    for (brand, written) in BRANDS {
        let run_together = words.iter().any(|word| {
            LURES.iter().any(|lure| *word == format!("{brand}{lure}") || *word == format!("{lure}{brand}"))
        });
        if run_together || (lured && words.contains(brand)) {
            return Some(written);
        }
    }
    None
}

/// What a project whose name reads like `brand`'s sign-in page is refused with.
pub fn sign_in_refusal(name: &str, brand: &str) -> String {
    format!("{name} reads like {brand}'s sign-in page, which a name here cannot: pick another.")
}

/// What Google's Web Risk lists an address for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Threat {
    SocialEngineering,
    Malware,
    UnwantedSoftware,
}

impl Threat {
    pub const ALL: [Self; 3] = [Self::SocialEngineering, Self::Malware, Self::UnwantedSoftware];

    /// As Web Risk's API names it.
    pub fn api_name(self) -> &'static str {
        match self {
            Self::SocialEngineering => "SOCIAL_ENGINEERING",
            Self::Malware => "MALWARE",
            Self::UnwantedSoftware => "UNWANTED_SOFTWARE",
        }
    }

    pub fn from_api_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|threat| threat.api_name() == name)
    }

    fn words(self) -> &'static str {
        match self {
            Self::SocialEngineering => "phishing",
            Self::Malware => "malware",
            Self::UnwantedSoftware => "unwanted software",
        }
    }
}

/// Why the check takes an app down: "Google's Web Risk lists https://shop.weft.app/ for phishing".
pub fn listing_reason(url: &str, threats: &[Threat]) -> String {
    let mut words: Vec<&str> = threats.iter().map(|t| t.words()).collect();
    words.sort_unstable();
    words.dedup();
    let listed = match words.as_slice() {
        [] => "a threat".to_owned(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    };
    format!("Google's Web Risk lists {url} for {listed}")
}

/// How long an app counts as new: asked about often.
pub const NEW_FOR: Duration = Duration::from_secs(7 * 24 * 3600);
/// How often a new app's address is asked about.
pub const NEW_EVERY: Duration = Duration::from_secs(30 * 60);
/// How often any other's is.
pub const OLD_EVERY: Duration = Duration::from_secs(24 * 3600);

/// Whether an address live since `live_since`, last asked about at `checked`, is due to be asked about at `now`:
/// never asked, every [`NEW_EVERY`] while it is new, every [`OLD_EVERY`] after.
pub fn check_due(live_since: Timestamp, checked: Option<Timestamp>, now: Timestamp) -> bool {
    let Some(checked) = checked else { return true };
    let every = if now.since(live_since) < NEW_FOR { NEW_EVERY } else { OLD_EVERY };
    now.since(checked) >= every
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_a_brand_with_a_lure_word_however_it_is_joined() {
        for name in [
            "paypal-login",
            "secure-chase-account",
            "paypallogin",
            "loginpaypal",
            "apple-id-verify",
            "dhl-update",
        ] {
            assert!(reads_like_a_sign_in(name).is_some(), "{name}");
        }
        assert_eq!(reads_like_a_sign_in("paypal-login"), Some("PayPal"));
        assert_eq!(
            sign_in_refusal("paypal-login", "PayPal"),
            "paypal-login reads like PayPal's sign-in page, which a name here cannot: pick another."
        );
    }

    #[test]
    fn lets_a_brand_alone_or_a_lure_alone_through() {
        for name in [
            "paypal-checkout-demo",
            "login-page",
            "apple-pie",
            "steampunk-login",
            "shop",
            "github-stats",
            "ledger-account",
            "github-support-bot",
        ] {
            assert_eq!(reads_like_a_sign_in(name), None, "{name}");
        }
    }

    #[test]
    fn says_what_an_address_is_listed_for() {
        let url = "https://shop.weft.app/";
        assert_eq!(
            listing_reason(url, &[Threat::SocialEngineering]),
            "Google's Web Risk lists https://shop.weft.app/ for phishing"
        );
        assert_eq!(
            listing_reason(url, &[Threat::UnwantedSoftware, Threat::Malware, Threat::SocialEngineering]),
            "Google's Web Risk lists https://shop.weft.app/ for malware, phishing and unwanted software"
        );
        for threat in Threat::ALL {
            assert_eq!(Threat::from_api_name(threat.api_name()), Some(threat));
        }
    }

    #[test]
    fn asks_about_a_new_app_every_half_hour_and_an_old_one_daily() {
        let live = Timestamp::from_millis(1_000_000_000);
        let at = |after: Duration| live.plus(after);
        assert!(check_due(live, None, live));
        let minutes = |m: u64| Duration::from_secs(m * 60);
        assert!(!check_due(live, Some(at(minutes(10))), at(minutes(39))));
        assert!(check_due(live, Some(at(minutes(10))), at(minutes(40))));
        let old = at(NEW_FOR + minutes(60));
        assert!(!check_due(live, Some(old), old.plus(minutes(30))));
        assert!(check_due(live, Some(old), old.plus(OLD_EVERY)));
    }
}
