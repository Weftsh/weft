use super::*;

const TOKEN: &str = "0123456789abcdef0123456789abcdef";

fn env(vars: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> + use<> {
    let vars: Vec<(String, String)> = vars.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
    move |name: &str| vars.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())
}

/// The relay the mail settings in `get` name, as the control plane finds it as it starts.
fn relay(get: &impl Fn(&str) -> Option<String>) -> Option<String> {
    let mailer = crate::mail_settings::mailer(get, |_| Ok(Vec::new())).unwrap();
    mailer.map(|(mailer, _)| mailer.relay().to_owned())
}

fn hosts(vars: &[(&str, &str)]) -> Vec<String> {
    let get = env(&[&[("WEFT_TOKEN", TOKEN)], vars].concat());
    let config = Config::from_env(&get).unwrap();
    reaches(&config, relay(&get).as_deref(), &get).into_iter().map(|reach| reach.host).collect()
}

#[test]
fn reaches_only_the_clouds_vercel_and_a_resolver_with_nothing_set() {
    assert_eq!(
        hosts(&[]),
        [
            "api.digitalocean.com:443",
            "api.hetzner.cloud:443",
            "api.vultr.com:443",
            "api.vercel.com:443",
            "the first nameserver in /etc/resolv.conf, port 53",
        ]
    );
}

#[test]
fn names_each_vendor_its_settings_turn_on_where_they_say_it_is() {
    let found = hosts(&[
        ("WEFT_DATABASE_URL", "postgres://weft@db.internal/weft"),
        ("WEFT_SECRET_KEY", TOKEN),
        ("WEFT_GITHUB_CLIENT_ID", "id"),
        ("WEFT_GITHUB_CLIENT_SECRET", "secret"),
        ("WEFT_GITHUB_URL", "https://github.example.com"),
        ("WEFT_GITHUB_API_URL", "https://github.example.com/api/v3"),
        ("WEFT_HETZNER_API_URL", "http://127.0.0.1:4702"),
        ("WEFT_CLOUDFLARE_TOKEN", "cf"),
        ("WEFT_SMTP_URL", "smtp://mail.example.com"),
        ("WEFT_ALERTS_FROM", "alerts@example.com"),
        ("WEFT_STRIPE_SECRET_KEY", "sk_test_stand_in"),
        ("WEFT_STRIPE_WEBHOOK_SECRET", "whsec_stand_in"),
        ("WEFT_STRIPE_PRICE", "price_plan"),
        ("WEFT_WEB_RISK_KEY", "e2e-web-risk"),
        ("WEFT_POSTHOG_KEY", "phc"),
        ("WEFT_DOMAIN_RESOLVER", "1.1.1.1:53"),
        ("WEFT_UPTIME_VIA", "127.0.0.1:8080"),
    ]);
    assert_eq!(
        found,
        [
            "db.internal:5432",
            "github.example.com:443",
            "github.example.com:443",
            "api.digitalocean.com:443",
            "127.0.0.1:4702",
            "api.vultr.com:443",
            "api.vercel.com:443",
            "api.cloudflare.com:443",
            "mail.example.com:587",
            "api.stripe.com:443",
            "webrisk.googleapis.com:443",
            "us.i.posthog.com:443",
            "1.1.1.1:53",
            "127.0.0.1:8080",
        ]
    );
}

#[test]
fn reaches_githubs_api_for_the_app_or_a_token_and_github_com_only_for_sign_in() {
    let app = hosts(&[("WEFT_GITHUB_TOKEN", "ghp_stand_in")]);
    assert!(
        app.contains(&"api.github.com:443".to_owned()) && !app.contains(&"github.com:443".to_owned()),
        "{app:?}"
    );
}

#[test]
fn never_says_a_password_a_url_holds() {
    let get = env(&[
        ("WEFT_TOKEN", TOKEN),
        ("WEFT_DATABASE_URL", "postgres://weft:the/db@password@[2001:db8::5]:6432/weft?sslmode=require"),
        ("WEFT_SECRET_KEY", TOKEN),
        ("WEFT_SMTP_URL", "smtps://weft:the-mail-password@smtp.example.com"),
        ("WEFT_ALERTS_FROM", "alerts@example.com"),
    ]);
    let config = Config::from_env(&get).unwrap();
    let said = said(&config, relay(&get).as_deref(), &get);
    assert!(!said.contains("password") && !said.contains("weft:"), "{said}");
    assert!(said.contains("  [2001:db8::5]:6432: what it keeps"), "{said}");
    assert!(said.contains("  smtp.example.com:465: alerts by email"), "{said}");
}

#[test]
fn says_which_addresses_teams_name_are_reached_only_where_public() {
    let get = env(&[("WEFT_TOKEN", TOKEN), ("WEFT_STORAGE_PRIVATE_ENDPOINTS", "1")]);
    let said = said(&Config::from_env(&get).unwrap(), None, &get);
    assert!(
        said.contains("  their buckets' endpoints, at any address (WEFT_STORAGE_PRIVATE_ENDPOINTS=1)"),
        "{said}"
    );
    assert!(said.contains("  their servers, over SSH, at public addresses only"), "{said}");
    assert!(
        said.contains("  their productions, checked from outside once a minute, at public addresses only"),
        "{said}"
    );
    assert!(
        said.contains("  their custom domains, their certificates checked, at public addresses only"),
        "{said}"
    );
}

#[test]
fn says_that_posthog_gets_the_control_planes_lines_too_only_where_they_are_sent() {
    let why = |vars: &[(&str, &str)]| {
        let get = env(&[&[("WEFT_TOKEN", TOKEN), ("WEFT_POSTHOG_KEY", "phc")], vars].concat());
        let found = reaches(&Config::from_env(&get).unwrap(), None, &get);
        found.into_iter().find(|reach| reach.host == "us.i.posthog.com:443").unwrap().why
    };
    assert_eq!(why(&[]), "product analytics in PostHog");
    assert_eq!(why(&[("WEFT_POSTHOG_LOGS", "0")]), "product analytics in PostHog");
    let both = "product analytics and the control plane's own log lines in PostHog";
    assert_eq!(why(&[("WEFT_POSTHOG_LOGS", "1")]), both);
}
