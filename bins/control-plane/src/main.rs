//! `weft-control-plane`: serve the API until interrupted.

use weft_adapter_cloudflare::Cloudflare;
use weft_adapter_crypto::{HmacSha256, XChaChaSealer};
use weft_adapter_fakes::{
    MemoryAccounts, MemoryBypass, MemoryDeployments, MemoryDomains, MemoryEnv, MemoryJobs, MemoryLogs,
    MemoryProjects, MemoryServers,
};
use weft_adapter_github::{GitHubAppClient, GitHubOAuth};
use weft_adapter_nameserver::{Authority, NameServer};
use weft_adapter_postgres::PgStores;
use weft_adapter_route53::Route53;
use weft_adapter_system::{RandomIds, SystemClock};
use weft_adapter_vercel::VercelApi;
use weft_adapter_webrisk::WebRisk;
use weft_control_plane::changes::Changes;
use weft_control_plane::loops::Loops;
use weft_control_plane::names::{self, Publisher, Settings};
use weft_control_plane::secret_keys::SecretKeys;
use weft_control_plane::stopping::signalled;
use weft_control_plane::telemetry::Events;
use weft_control_plane::{AppState, Config, InMemory, Postgres, StoreSet, Stores, router};

/// jemalloc in place of the C library's allocator (decision 0103).
#[global_allocator]
static ALLOCATOR: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Each job's lines in its span, and its telemetry event, as product analytics too where a PostHog key is set.
    let telemetry = weft_control_plane::telemetry::init()?;
    let config = Config::from_env(|key| std::env::var(key).ok())?;
    // Panics go to error tracking too, where a PostHog key is set.
    if let Some(posthog) = &config.posthog {
        weft_control_plane::errors::report_panics(&posthog.host, &posthog.key);
    }
    // Every key the control plane derives from WEFT_SECRET_KEY, and the key beside it while it changes (decision 0176);
    // without one, keys that live as long as this process.
    let keys = SecretKeys::from_env(config.secret_key.as_deref(), |key| std::env::var(key).ok())?;
    let sealer = XChaChaSealer::ephemeral();
    match &config.database_url {
        Some(url) => {
            let stores =
                weft_control_plane::database_settings::connect(url, |key| std::env::var(key).ok()).await?;
            eprintln!("projects, deployments, jobs and variables are kept in Postgres");
            let stores = every_store(&stores);
            // Claims held here hear of changes made on the other control planes on this database (decision 0043).
            let changes = Changes::shared(stores.0.change_feed())
                .await
                .map_err(|e| anyhow::anyhow!("listening for changes on WEFT_DATABASE_URL: {e}"))?;
            let installations = stores.0.clone();
            let state = AppState::<Postgres>::new(stores, RandomIds, SystemClock, sealer, &config)
                .with_changes(changes);
            let state = keyed(state, keys);
            let state = with_weft_app(state, &config, installations)?;
            serve(with_github(state, &config), &config, telemetry).await
        }
        None => {
            eprintln!(
                "projects, deployments, jobs and variables are kept in memory: set WEFT_DATABASE_URL and \
                 WEFT_SECRET_KEY to keep them"
            );
            let stores = (
                MemoryProjects::default(),
                MemoryDeployments::default(),
                MemoryJobs::default(),
                MemoryServers::default(),
                MemoryEnv::default(),
                MemoryLogs::default(),
                MemoryDomains::default(),
                MemoryBypass::default(),
                MemoryAccounts::default(),
                weft_adapter_fakes::MemoryClouds::default(),
                weft_adapter_fakes::MemoryActivity::default(),
                weft_adapter_fakes::MemoryIdempotency::default(),
                weft_adapter_fakes::MemoryStorage::default(),
                weft_adapter_fakes::MemoryMetrics::default(),
                weft_adapter_fakes::MemoryUptime::default(),
                weft_adapter_fakes::MemoryBackgroundJobs::default(),
                weft_adapter_fakes::MemoryRollouts::default(),
                weft_adapter_fakes::MemoryDiskWrites::default(),
                weft_adapter_fakes::MemoryBilling::default(),
                weft_adapter_fakes::MemoryAllowances::default(),
                weft_adapter_fakes::MemoryAbuse::default(),
                weft_adapter_fakes::MemoryUploads::default(),
                weft_adapter_fakes::MemoryAppStates::default(),
                weft_adapter_fakes::MemoryNetworks::default(),
                weft_adapter_fakes::MemoryShareLinks::default(),
                weft_adapter_fakes::MemoryAppKeys::default(),
            );
            let state =
                keyed(AppState::<InMemory>::new(stores, RandomIds, SystemClock, sealer, &config), keys);
            let state = with_weft_app(state, &config, weft_adapter_fakes::MemoryInstallations::default())?;
            serve(with_github(state, &config), &config, telemetry).await
        }
    }
}

/// One pool serves every store.
fn every_store(s: &PgStores) -> StoreSet<Postgres> {
    (
        s.clone(),
        s.clone(),
        s.clone(),
        s.clone(),
        s.clone(),
        s.clone(),
        s.clone(),
        s.clone(),
        s.clone(),
        s.clone(),
        s.clone(),
        s.clone(),
        s.clone(),
        s.clone(),
        s.clone(),
        s.clone(),
        s.clone(),
        s.clone(),
        s.clone(),
        s.clone(),
        s.clone(),
        s.clone(),
        s.clone(),
        s.clone(),
        s.clone(),
        s.clone(),
    )
}

/// Seals, signs and checks under the keys the secret key derives, when the control plane was given one.
fn keyed<S: Stores>(state: AppState<S>, keys: Option<SecretKeys>) -> AppState<S> {
    match keys {
        Some(keys) => state.with_secret_keys(keys),
        None => state,
    }
}

/// Weft's GitHub App, when it is configured, its key read from its file once (decision 0045).
fn with_weft_app<S: Stores>(
    state: AppState<S>,
    config: &Config,
    installations: impl weft_ports::InstallationStore + 'static,
) -> anyhow::Result<AppState<S>> {
    let Some(app) = &config.weft_app else {
        eprintln!(
            "private repositories are off: set WEFT_GITHUB_APP_ID, WEFT_GITHUB_APP_SLUG and WEFT_GITHUB_APP_KEY"
        );
        return Ok(state);
    };
    let pem = std::fs::read_to_string(&app.key_path)
        .map_err(|e| anyhow::anyhow!("WEFT_GITHUB_APP_KEY {}: {e}", app.key_path.display()))?;
    let urls = &config.github_urls;
    let client = GitHubAppClient::at(&app.id, &app.slug, &pem, &urls.web, &urls.api)
        .map_err(|e| anyhow::anyhow!("WEFT_GITHUB_APP_KEY {}: {e}", app.key_path.display()))?;
    eprintln!(
        "private repositories are cloned and pull requests commented through the GitHub App {} (setup URL {}/v1/github/installed)",
        app.slug, config.public_url
    );
    let comments = weft_adapter_github::GitHubPullRequests::without_token(&urls.api);
    Ok(state.with_github_app(client, installations).with_app_pull_requests(comments))
}

/// GitHub's webhook, sign-in and pull request comments, each when it is configured.
fn with_github<S: Stores>(state: AppState<S>, config: &Config) -> AppState<S> {
    // Importing needs nothing set up: each import brings its own Vercel token.
    let state =
        state.with_importer(config.vercel_api.as_deref().map_or_else(VercelApi::default, VercelApi::at));
    let state = match &config.posthog {
        Some(posthog) => {
            eprintln!("product analytics go to PostHog at {}", posthog.host);
            state.with_analytics(weft_adapter_posthog::PostHog::new(&posthog.host, &posthog.key))
        }
        None => state,
    };
    let state = match &config.github_token {
        Some(token) => {
            eprintln!(
                "pull requests get their preview's link as a comment, with WEFT_GITHUB_TOKEN where the App does not"
            );
            state.with_pull_requests(weft_adapter_github::GitHubPullRequests::at(
                token,
                &config.github_urls.api,
            ))
        }
        None => state,
    };
    let state = match &config.github_webhook_secret {
        Some(secret) => state.with_github_webhook(HmacSha256::new(secret)),
        None => state,
    };
    match &config.github_app {
        Some(app) => {
            eprintln!("people sign in with GitHub at {}/v1/auth/github", config.public_url);
            let urls = &config.github_urls;
            state.with_github(GitHubOAuth::at(&app.client_id, &app.client_secret, &urls.web, &urls.api))
        }
        None => {
            eprintln!(
                "GitHub sign-in is off: set WEFT_GITHUB_CLIENT_ID and WEFT_GITHUB_CLIENT_SECRET to turn it on"
            );
            state
        }
    }
}

/// Hosted billing (decision 0087), when the operator gave Stripe's settings: refuses to start when the price is not
/// the plan, so what people are shown is what Stripe charges; starts when Stripe cannot be reached, and a checkout
/// checks again.
async fn bill<S: Stores>(state: AppState<S>, config: &Config) -> anyhow::Result<AppState<S>> {
    let Some(stripe) = &config.stripe else {
        eprintln!("billing is off: nothing is charged, asked for or refused (set WEFT_STRIPE_* to bill)");
        return Ok(state);
    };
    let client = std::sync::Arc::new(weft_adapter_stripe::Stripe::at(&stripe.api, &stripe.secret_key));
    let state = state.with_stripe(client, &stripe.webhook_secret, &stripe.price);
    let checked = match state.plan() {
        Some(plan) => plan.price_is_the_plan().await,
        None => Ok(true),
    };
    match checked {
        Ok(true) => eprintln!(
            "teams are billed through Stripe at {}: $5.00 a month with 2 servers, $3.00 for each after; Stripe's \
             webhook is {}/v1/webhooks/stripe",
            stripe.price, config.public_url
        ),
        Ok(false) => anyhow::bail!(
            "WEFT_STRIPE_PRICE {} is not the plan: make it monthly and graduated, the first 2 units for a flat $5.00 \
             and each after for $3.00 (decision 0087)",
            stripe.price
        ),
        Err(weft_application::PlanError::Unreachable(why)) => {
            eprintln!("billing is on, but Stripe could not be reached to check WEFT_STRIPE_PRICE: {why}");
        }
        Err(error) => anyhow::bail!("WEFT_STRIPE_PRICE {}: {error}", stripe.price),
    }
    Ok(state)
}

/// Google's Web Risk asked about each production's address when the operator gave its key (decision 0089).
fn check_reputation<S: Stores>(state: AppState<S>, config: &Config) -> AppState<S> {
    let Some(web_risk) = &config.web_risk else {
        eprintln!("apps' addresses are not checked against Web Risk (set WEFT_WEB_RISK_KEY to check them)");
        return state;
    };
    let api = web_risk.api.as_deref();
    eprintln!(
        "each production's address is checked with Web Risk at {}",
        api.unwrap_or("webrisk.googleapis.com")
    );
    let client = api.map_or_else(|| WebRisk::new(&web_risk.key), |api| WebRisk::at(api, &web_risk.key));
    state.with_reputation(std::sync::Arc::new(client))
}

/// Each custom domain checked as a visitor's machine finds it (decision 0098), unless nothing can be asked.
fn check_domains<S: Stores>(state: AppState<S>) -> anyhow::Result<AppState<S>> {
    use weft_control_plane::domain_check_settings::Settings as Checks;
    let settings = Checks::from_env(|key| std::env::var(key).ok()).map_err(anyhow::Error::msg)?;
    Ok(match settings.checking() {
        Ok((checking, said)) => {
            eprintln!("{said}");
            state.with_domain_checks(checking)
        }
        Err(why) => {
            eprintln!("custom domains are not checked: {why}");
            state
        }
    })
}

/// Alerts mailed through the operator's relay (decision 0100), when `WEFT_SMTP_URL` and `WEFT_ALERTS_FROM` name one,
/// and that relay's `host:port`.
fn mail<S: Stores>(state: AppState<S>) -> anyhow::Result<(AppState<S>, Option<String>)> {
    let read = |path: &str| std::fs::read(path);
    match weft_control_plane::mail_settings::mailer(|key| std::env::var(key).ok(), read)
        .map_err(anyhow::Error::msg)?
    {
        Some((mailer, said)) => {
            eprintln!("{said}");
            let relay = mailer.relay().to_owned();
            Ok((state.with_mailer(mailer), Some(relay)))
        }
        None => {
            eprintln!("alerts are not mailed: set WEFT_SMTP_URL and WEFT_ALERTS_FROM to mail them");
            Ok((state, None))
        }
    }
}

async fn serve<S: Stores>(state: AppState<S>, config: &Config, telemetry: Events) -> anyhow::Result<()> {
    let (state, relay) = mail(check_domains(check_reputation(bill(state, config).await?, config))?)?;
    let env = |key: &str| std::env::var(key).ok();
    eprintln!("{}", weft_control_plane::egress::said(config, relay.as_deref(), &env));
    eprintln!("{}", weft_control_plane::cookie_reach::said(config));
    if let Some(said) = config.abuse.said() {
        eprintln!("{said}");
    }
    eprintln!("{}", config.abuse.api.said());
    if let Some(keys) = &state.secret_keys {
        // Stops before serving when it holds no key some sealed value is under (decision 0176).
        let standing = weft_control_plane::rekeying::standing(&state, &keys.sealer)
            .await
            .map_err(|e| anyhow::anyhow!("reading the sealed values to check the secret key: {e}"))?;
        eprintln!("{}", weft_control_plane::rekeying::said(keys, &standing).map_err(anyhow::Error::msg)?);
    }
    let listener = tokio::net::TcpListener::bind(config.listen).await?;
    eprintln!("weft control plane on http://{}", listener.local_addr()?);
    if config.agent_token.is_none() {
        eprintln!("servers' agents call in with their own keys; set WEFT_AGENT_TOKEN to start one by hand");
    }
    let probe = weft_control_plane::uptime::probe(std::env::var("WEFT_UPTIME_VIA").ok().as_deref())
        .map_err(anyhow::Error::msg)?;
    let mut loops = Loops::of(&state, probe);
    weft_control_plane::telemetry::start(&state, telemetry, &mut loops);
    // Answers until the control plane stops.
    let _names = publish_names(&state, config, &mut loops).await?;
    let changes = state.changes.clone();
    let (failed, failure) = tokio::sync::oneshot::channel();
    let stopping = async move {
        tokio::select! {
            () = signalled() => eprintln!("weft control plane stopping: answering what is in flight"),
            ended = loops.first_ended() => drop(failed.send(ended)),
        }
        changes.close();
    };
    axum::serve(listener, router(state)).with_graceful_shutdown(stopping).await?;
    if let Ok(ended) = failure.await {
        // What runs the control plane starts it again once it ends: one that served on without the loop never was.
        anyhow::bail!("{ended}, so the control plane stops, to be started again");
    }
    Ok(())
}

/// Weft's names in DNS, where the operator says (decision 0050): answered by the control plane itself
/// (`WEFT_DNS_LISTEN`) or published in their Cloudflare zones (`WEFT_CLOUDFLARE_TOKEN`) or Route 53 hosted
/// zones (`WEFT_ROUTE53_ACCESS_KEY_ID`), with the loop that
/// keeps them where apps run. What answers, when the control plane does, is kept until it stops.
async fn publish_names<S: Stores>(
    state: &AppState<S>,
    config: &Config,
    loops: &mut Loops,
) -> anyhow::Result<Option<weft_adapter_nameserver::Serving>> {
    let settings =
        Settings::from_env(|key| std::env::var(key).ok(), &config.public_url).map_err(anyhow::Error::msg)?;
    let domains = [config.platform_domain.as_str(), config.previews_domain.as_str()];
    let Some(settings) = settings else {
        eprintln!(
            "app names are not published: set WEFT_DNS_LISTEN to answer for {} and {} here, or WEFT_CLOUDFLARE_TOKEN \
             or WEFT_ROUTE53_ACCESS_KEY_ID to publish them in their Cloudflare or Route 53 zones",
            domains[0], domains[1]
        );
        return Ok(None);
    };
    let (settle, private) = (settings.settle(), settings.private);
    let also = if private { "; private addresses are published too" } else { "" };
    match settings.publisher {
        Publisher::Answer { listen, nameservers } => {
            let named: Vec<&str> = nameservers.iter().map(String::as_str).collect();
            let authority =
                Authority::new(&domains, &named).map_err(|e| anyhow::anyhow!("WEFT_DNS_NAMESERVERS: {e}"))?;
            let server = NameServer::new(authority);
            let serving =
                server.serve(listen).await.map_err(|e| anyhow::anyhow!("WEFT_DNS_LISTEN {listen}: {e}"))?;
            eprintln!(
                "app names under {} and {} are answered at {} over UDP and TCP; name servers: {}{also}",
                domains[0],
                domains[1],
                serving.address,
                nameservers.join(", ")
            );
            loops.start("names", names::run(state.clone(), server, private, settle));
            Ok(Some(serving))
        }
        Publisher::Route53 { credentials, api } => {
            eprintln!(
                "app names under {} and {} are published in their Route 53 hosted zones{also}",
                domains[0], domains[1]
            );
            loops.start(
                "names",
                names::run(state.clone(), Route53::at(&api, credentials, &domains), private, settle),
            );
            Ok(None)
        }
        Publisher::Cloudflare { token, api } => {
            eprintln!(
                "app names under {} and {} are published in their Cloudflare zones{also}",
                domains[0], domains[1]
            );
            loops.start(
                "names",
                names::run(state.clone(), Cloudflare::at(&api, &token, &domains), private, settle),
            );
            Ok(None)
        }
    }
}
