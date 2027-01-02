//! `config.rs`'s tests: every setting read from the environment, with its default and what it refuses.

use super::*;

fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let pairs: Vec<(String, String)> =
        pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
    move |key| pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
}

#[test]
fn starts_on_localhost_with_a_token() {
    let config = Config::from_env(env(&[("WEFT_TOKEN", &"t".repeat(32))])).unwrap();
    assert_eq!(config.listen.to_string(), "127.0.0.1:4700");
    assert_eq!(config.platform_domain, "weft.localhost");
    assert_eq!(config.database_url, None);
}

#[test]
fn keeps_its_data_in_postgres_when_given_one() {
    let token = "t".repeat(32);
    let url = "postgres://weft@127.0.0.1/weft";
    let key = "ab".repeat(32);
    let with = [("WEFT_TOKEN", token.as_str()), ("WEFT_DATABASE_URL", url), ("WEFT_SECRET_KEY", &key)];
    let config = Config::from_env(env(&with)).unwrap();
    assert_eq!(config.database_url.as_deref(), Some(url));
    let keyless = Config::from_env(env(&[("WEFT_TOKEN", &token), ("WEFT_DATABASE_URL", url)]));
    assert_eq!(keyless, Err(ConfigError::MissingSecretKey));
    let mysql = Config::from_env(env(&[("WEFT_TOKEN", &token), ("WEFT_DATABASE_URL", "mysql://x/y")]));
    assert_eq!(mysql, Err(ConfigError::BadDatabaseUrl));
}

#[test]
fn refuses_to_start_without_a_strong_token() {
    assert_eq!(Config::from_env(env(&[])), Err(ConfigError::MissingToken));
    assert_eq!(Config::from_env(env(&[("WEFT_TOKEN", "short")])), Err(ConfigError::ShortToken));
    let bad = Config::from_env(env(&[("WEFT_TOKEN", &"t".repeat(32)), ("WEFT_LISTEN", "nope")]));
    assert_eq!(bad, Err(ConfigError::BadListen("nope".to_owned())));
}

#[test]
fn signs_people_in_with_a_whole_github_app_only() {
    let token = "t".repeat(32);
    let both = [
        ("WEFT_TOKEN", token.as_str()),
        ("WEFT_GITHUB_CLIENT_ID", "Iv1.x"),
        ("WEFT_GITHUB_CLIENT_SECRET", "s"),
    ];
    let config = Config::from_env(env(&both)).unwrap();
    assert_eq!(config.github_app.map(|app| app.client_id).as_deref(), Some("Iv1.x"));
    assert_eq!(config.public_url, "http://127.0.0.1:4700");
    let half = [("WEFT_TOKEN", token.as_str()), ("WEFT_GITHUB_CLIENT_ID", "Iv1.x")];
    assert_eq!(Config::from_env(env(&half)), Err(ConfigError::HalfAGitHubApp));
    for bad in ["ftp://x", "http://"] {
        let bad = [("WEFT_TOKEN", token.as_str()), ("WEFT_PUBLIC_URL", bad)];
        assert_eq!(Config::from_env(env(&bad)), Err(ConfigError::BadPublicUrl));
    }
}

#[test]
fn signs_in_with_github_com_unless_told_of_another_github() {
    let token = "t".repeat(32);
    let config = Config::from_env(env(&[("WEFT_TOKEN", &token)])).unwrap();
    assert_eq!(config.github_urls, GitHubUrls::github_com());
    let enterprise = [
        ("WEFT_TOKEN", token.as_str()),
        ("WEFT_GITHUB_URL", "https://github.acme.example/"),
        ("WEFT_GITHUB_API_URL", "https://github.acme.example/api/v3"),
    ];
    let urls = Config::from_env(env(&enterprise)).unwrap().github_urls;
    assert_eq!(
        (urls.web.as_str(), urls.api.as_str()),
        ("https://github.acme.example", "https://github.acme.example/api/v3")
    );
    let bad = [("WEFT_TOKEN", token.as_str()), ("WEFT_GITHUB_API_URL", "github.acme.example")];
    assert_eq!(Config::from_env(env(&bad)), Err(ConfigError::BadGitHubUrl("WEFT_GITHUB_API_URL")));
}

#[test]
fn creates_servers_through_each_providers_own_api_unless_told_of_another() {
    let token = "t".repeat(32);
    let config = Config::from_env(env(&[("WEFT_TOKEN", &token)])).unwrap();
    assert_eq!(config.cloud_apis, CloudApis::default());
    let stand_in = [("WEFT_TOKEN", token.as_str()), ("WEFT_HETZNER_API_URL", "http://127.0.0.1:4702/")];
    let apis = Config::from_env(env(&stand_in)).unwrap().cloud_apis;
    assert_eq!(apis.hetzner.as_deref(), Some("http://127.0.0.1:4702"));
    assert_eq!((apis.digitalocean, apis.vultr), (None, None));
    let bad = [("WEFT_TOKEN", token.as_str()), ("WEFT_VULTR_API_URL", "api.vultr.com")];
    assert_eq!(Config::from_env(env(&bad)), Err(ConfigError::BadApiUrl("WEFT_VULTR_API_URL")));
}

#[test]
fn offers_the_previews_wildcard_unless_the_operator_turns_it_off() {
    let token = "t".repeat(32);
    let with =
        |value: &str| Config::from_env(env(&[("WEFT_TOKEN", &token), ("WEFT_PREVIEW_WILDCARD", value)]));
    assert!(Config::from_env(env(&[("WEFT_TOKEN", &token)])).unwrap().preview_wildcard);
    assert!(with("").unwrap().preview_wildcard);
    assert!(with("1").unwrap().preview_wildcard);
    assert!(!with("0").unwrap().preview_wildcard);
    assert!(!with("false").unwrap().preview_wildcard);
    let bad = Err(ConfigError::BadSwitch("WEFT_PREVIEW_WILDCARD", "maybe".to_owned()));
    assert_eq!(with("maybe"), bad);
}

#[test]
fn lets_in_only_the_people_members_add_unless_open_to_sign_up() {
    let token = "t".repeat(32);
    let with = |value: &str| Config::from_env(env(&[("WEFT_TOKEN", &token), ("WEFT_OPEN_SIGN_UP", value)]));
    assert!(!Config::from_env(env(&[("WEFT_TOKEN", &token)])).unwrap().open_sign_up);
    assert!(with("1").unwrap().open_sign_up);
    assert!(with("true").unwrap().open_sign_up);
    assert!(!with("0").unwrap().open_sign_up);
    assert_eq!(with("yes please"), Err(ConfigError::BadOpenSignUp("yes please".to_owned())));
}

#[test]
fn imports_through_vercels_own_api_unless_told_of_another() {
    let token = "t".repeat(32);
    assert_eq!(Config::from_env(env(&[("WEFT_TOKEN", &token)])).unwrap().vercel_api, None);
    let stand_in = [("WEFT_TOKEN", token.as_str()), ("WEFT_VERCEL_API_URL", "http://127.0.0.1:4703/")];
    let config = Config::from_env(env(&stand_in)).unwrap();
    assert_eq!(config.vercel_api.as_deref(), Some("http://127.0.0.1:4703"));
    let bad = [("WEFT_TOKEN", token.as_str()), ("WEFT_VERCEL_API_URL", "api.vercel.com")];
    assert_eq!(Config::from_env(env(&bad)), Err(ConfigError::BadApiUrl("WEFT_VERCEL_API_URL")));
}

#[test]
fn freezes_previews_after_fifteen_idle_minutes_unless_told_otherwise() {
    let token = "t".repeat(32);
    let with =
        |value: &str| Config::from_env(env(&[("WEFT_TOKEN", &token), ("WEFT_FREEZE_PREVIEWS_AFTER", value)]));
    assert_eq!(Config::from_env(env(&[("WEFT_TOKEN", &token)])).unwrap().freeze_previews_after, Some(900));
    assert_eq!(with("5").unwrap().freeze_previews_after, Some(300));
    assert_eq!(with("never").unwrap().freeze_previews_after, None);
    assert_eq!(with("0").unwrap().freeze_previews_after, None);
    assert_eq!(with("soon"), Err(ConfigError::BadFreezeAfter("soon".to_owned())));
}

#[test]
fn clones_through_weft_s_github_app_only_when_all_of_it_is_set() {
    let token = "t".repeat(32);
    let all = [
        ("WEFT_TOKEN", token.as_str()),
        ("WEFT_GITHUB_APP_ID", "1234"),
        ("WEFT_GITHUB_APP_SLUG", "weft-deploy"),
        ("WEFT_GITHUB_APP_KEY", "/etc/weft/app.pem"),
    ];
    let app = Config::from_env(env(&all)).unwrap().weft_app.unwrap();
    assert_eq!((app.id.as_str(), app.slug.as_str()), ("1234", "weft-deploy"));
    assert_eq!(app.key_path, std::path::PathBuf::from("/etc/weft/app.pem"));
    let without_key =
        [("WEFT_TOKEN", token.as_str()), ("WEFT_GITHUB_APP_ID", "1"), ("WEFT_GITHUB_APP_SLUG", "w")];
    assert_eq!(Config::from_env(env(&without_key)), Err(ConfigError::HalfAWeftApp));
    assert_eq!(Config::from_env(env(&[("WEFT_TOKEN", token.as_str())])).unwrap().weft_app, None);
}

#[test]
fn checks_only_public_buckets_unless_told_private_ones_are_allowed() {
    let token = "a".repeat(64);
    let with = |value: &str| {
        Config::from_env(env(&[("WEFT_TOKEN", &token), ("WEFT_STORAGE_PRIVATE_ENDPOINTS", value)]))
    };
    assert!(!Config::from_env(env(&[("WEFT_TOKEN", &token)])).unwrap().private_buckets);
    assert!(with("1").unwrap().private_buckets);
    assert_eq!(
        with("maybe"),
        Err(ConfigError::BadSwitch("WEFT_STORAGE_PRIVATE_ENDPOINTS", "maybe".to_owned()))
    );
}

#[test]
fn reaches_servers_over_ssh_only_at_public_addresses_unless_told_private_ones_are_allowed() {
    let token = "a".repeat(64);
    let with =
        |value: &str| Config::from_env(env(&[("WEFT_TOKEN", &token), ("WEFT_SSH_PRIVATE_ADDRESSES", value)]));
    assert!(!Config::from_env(env(&[("WEFT_TOKEN", &token)])).unwrap().private_ssh);
    assert!(with("1").unwrap().private_ssh);
    assert_eq!(with("yes"), Err(ConfigError::BadSwitch("WEFT_SSH_PRIVATE_ADDRESSES", "yes".to_owned())));
}

#[test]
fn has_a_demo_only_where_the_operator_turns_it_on() {
    let token = "a".repeat(64);
    let with = |value: &str| Config::from_env(env(&[("WEFT_TOKEN", &token), ("WEFT_DEMO", value)]));
    assert!(!Config::from_env(env(&[("WEFT_TOKEN", &token)])).unwrap().demo);
    for (value, on) in [("1", true), ("true", true), ("0", false), ("false", false), ("", false)] {
        assert_eq!(with(value).unwrap().demo, on, "WEFT_DEMO={value}");
    }
    let bad = with("on").unwrap_err();
    assert_eq!(bad, ConfigError::BadSwitch("WEFT_DEMO", "on".to_owned()));
    assert!(bad.to_string().contains("WEFT_DEMO"), "{bad}");
}

#[test]
fn never_shows_a_secret_in_debug_output() {
    let (token, agent, key) = ("operator-token-".repeat(3), "agent-token-".repeat(3), "cd".repeat(32));
    let config = Config::from_env(env(&[
        ("WEFT_TOKEN", &token),
        ("WEFT_AGENT_TOKEN", &agent),
        ("WEFT_DATABASE_URL", "postgres://weft:database-password@127.0.0.1/weft"),
        ("WEFT_SECRET_KEY", &key),
        ("WEFT_GITHUB_WEBHOOK_SECRET", "webhook-secret"),
        ("WEFT_GITHUB_TOKEN", "github-token"),
        ("WEFT_GITHUB_CLIENT_ID", "Iv1.x"),
        ("WEFT_GITHUB_CLIENT_SECRET", "client-secret"),
    ]))
    .unwrap();
    let shown = format!("{config:?} {config:#?}");
    for secret in
        [&token, &agent, &key, "database-password", "webhook-secret", "github-token", "client-secret"]
    {
        assert!(!shown.contains(secret), "{secret} in {shown}");
    }
    assert!(shown.contains("127.0.0.1:4700"), "{shown}");
}

#[test]
fn environment_is_production_unless_it_says_preview_or_development() {
    let token = "t".repeat(32);
    let word = |pairs: &[(&str, &str)]| Config::from_env(env(pairs)).unwrap().environment;
    assert_eq!(word(&[("WEFT_TOKEN", &token)]), "production");
    assert_eq!(word(&[("WEFT_TOKEN", &token), ("WEFT_ENVIRONMENT", "preview")]), "preview");
    assert_eq!(word(&[("WEFT_TOKEN", &token), ("WEFT_ENVIRONMENT", "development")]), "development");
    assert_eq!(word(&[("WEFT_TOKEN", &token), ("WEFT_ENVIRONMENT", "staging")]), "production");
}
