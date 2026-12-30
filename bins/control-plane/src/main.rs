//! `weft-control-plane`: serve the API until interrupted.

use std::path::Path;

use weft_adapter_crypto::{Argon2id, HmacSha256, XChaChaSealer};
use weft_adapter_fakes::{
    MemoryAccounts, MemoryActivity, MemoryBypass, MemoryDeployments, MemoryDomains, MemoryEnv,
    MemoryInstallations, MemoryJobs, MemoryLogs, MemoryMarketplace, MemoryProjects, MemoryServers,
};
use weft_adapter_github::{GitHubAppClient, GitHubOAuth};
use weft_adapter_posthog::PostHog;
use weft_adapter_system::{RandomIds, SystemClock};
use weft_adapter_vercel::VercelApi;
use weft_adapter_webrisk::WebRisk;
use weft_control_plane::analytics_id::AnalyticsKey;
use weft_control_plane::changes::Changes;
use weft_control_plane::loops::Loops;
use weft_control_plane::names_publish::publish_names;
use weft_control_plane::posthog_log_settings;
use weft_control_plane::posthog_logs::Kept;
use weft_control_plane::secret_keys::SecretKeys;
use weft_control_plane::stopping::signalled;
use weft_control_plane::telemetry::Events;
use weft_control_plane::{AppState, Config, InMemory, Postgres, Stores, router, trust};
use weft_reach::Trust;

/// jemalloc in place of the C library's allocator (decision 0103).
#[global_allocator]
static ALLOCATOR: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

fn main() -> anyhow::Result<()> {
    let mut words = std::env::args_os().skip(1);
    if words.next().is_some_and(|word| word == "digest-password") {
        return digest_password(words.next().is_some());
    }
    run()
}

#[tokio::main]
async fn run() -> anyhow::Result<()> {
    // Before anything can stop it, so that a start that fails says which build it was.
    eprintln!("weft control plane {} is starting", weft_contracts::release());
    // Each job's lines in its span, and its telemetry event, as product analytics too where a PostHog key is set.
    let (telemetry, logs) = weft_control_plane::telemetry::init()?;
    // After it, or nobody would hear that it failed.
    weft_control_plane::serving::raise_open_files();
    let config = Config::from_env(|key| std::env::var(key).ok())?;
    // Its own lines go to PostHog too where the operator says so: those from here on (decision 0262).
    let sent_from = posthog_log_settings::sent_from(config.posthog.as_ref(), |key| std::env::var(key).ok())
        .map_err(anyhow::Error::msg)?;
    let logs = sent_from.and_then(|level| Some((level, logs.on(level)?)));
    eprintln!("{}", posthog_log_settings::said(config.posthog.as_ref(), sent_from));
    let roots = trust::named(|key| std::env::var(key).ok());
    // Panics go to error tracking too, where a PostHog key is set.
    if let Some(posthog) = &config.posthog {
        weft_control_plane::errors::report_panics(&posthog.host, &posthog.key, roots.clone());
    }
    let trust = trusting(roots.as_deref());
    // Every key the control plane derives from WEFT_SECRET_KEY, and the key beside it while it changes (decision 0176);
    // without one, keys that live as long as this process.
    let keys = SecretKeys::from_env(config.secret_key.as_deref(), |key| std::env::var(key).ok())?;
    let sealer = XChaChaSealer::ephemeral();
    match &config.database_url {
        Some(url) => {
            let stores =
                weft_control_plane::database_settings::connect(url, |key| std::env::var(key).ok()).await?;
            eprintln!("projects, deployments, jobs and variables are kept in Postgres");
            let stores = Postgres::every_store(&stores);
            // Claims held here hear of changes made on the other control planes on this database (decision 0043).
            let changes = Changes::shared(stores.0.change_feed())
                .await
                .map_err(|e| anyhow::anyhow!("listening for changes on WEFT_DATABASE_URL: {e}"))?;
            let installations = stores.0.clone();
            // Every control plane on this database knows a team by the same id in product analytics (decision 0028).
            let analytics_key =
                AnalyticsKey::read(config.posthog.is_some(), installations.analytics_key()).await?;
            let state = AppState::<Postgres>::new(stores, RandomIds, SystemClock, sealer, &config, &trust)
                .with_changes(changes)
                .with_database(&installations)
                .with_analytics_key(analytics_key);
            let state = with_weft_app(keyed(state, keys), &config, &trust, installations)?;
            serve(with_github(state, &config, &trust), &config, &trust, telemetry, logs).await
        }
        None => {
            eprintln!(
                "projects, deployments, jobs and variables are kept in memory: set WEFT_DATABASE_URL and \
                 WEFT_SECRET_KEY to keep them"
            );
            let (projects, env, activity): (MemoryProjects, MemoryEnv, MemoryActivity) = Default::default();
            let (deployments, servers) =
                (MemoryDeployments::beside(&projects), MemoryServers::beside(&activity));
            let marketplace = MemoryMarketplace::beside(&projects, &env, &activity, &servers);
            let stores = (
                projects,
                deployments,
                MemoryJobs::default(),
                servers,
                env,
                MemoryLogs::default(),
                MemoryDomains::default(),
                MemoryBypass::default(),
                MemoryAccounts::default(),
                weft_adapter_fakes::MemoryClouds::default(),
                activity,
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
                marketplace,
                weft_adapter_fakes::MemoryShareLinks::default(),
                weft_adapter_fakes::MemoryAppKeys::default(),
                weft_adapter_fakes::MemoryReferrals::default(),
                weft_adapter_fakes::MemoryHygiene::default(),
                weft_adapter_fakes::MemoryWebhooks::default(),
            );
            let state = AppState::<InMemory>::new(stores, RandomIds, SystemClock, sealer, &config, &trust);
            let state = with_weft_app(keyed(state, keys), &config, &trust, MemoryInstallations::default())?;
            serve(with_github(state, &config, &trust), &config, &trust, telemetry, logs).await
        }
    }
}

/// `digest-password`: the digest of a password for `WEFT_DEMO_REVIEWER_DIGEST` (decision 2432), and nothing started.
fn digest_password(given_more: bool) -> anyhow::Result<()> {
    anyhow::ensure!(
        !given_more,
        "digest-password reads the password from standard input and takes nothing else: other programs can read what a \
         command is given, so if that was the password, choose another"
    );
    let digest = weft_control_plane::reviewer::digest_password(std::io::stdin().lock(), &Argon2id)?;
    println!("{}", digest.as_str());
    Ok(())
}

/// Whose word every vendor's client takes for a certificate (decision 2228).
fn trusting(roots: Option<&Path>) -> Trust {
    if let Some(file) = roots {
        eprintln!("{}", trust::said(file));
    }
    trust::of(roots)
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
    trust: &Trust,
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
    let client = GitHubAppClient::at(&app.id, &app.slug, &pem, &urls.web, &urls.api, trust)
        .map_err(|e| anyhow::anyhow!("WEFT_GITHUB_APP_KEY {}: {e}", app.key_path.display()))?;
    eprintln!(
        "private repositories are cloned and pull requests commented through the GitHub App {} (setup URL {}/v1/github/installed)",
        app.slug, config.public_url
    );
    let comments = weft_adapter_github::GitHubPullRequests::without_token(&urls.api, trust);
    Ok(state.with_github_app(client, installations).with_app_pull_requests(comments))
}

/// GitHub's webhook, sign-in and pull request comments, each when it is configured.
fn with_github<S: Stores>(state: AppState<S>, config: &Config, trust: &Trust) -> AppState<S> {
    // Importing needs nothing set up: each import brings its own Vercel token.
    let vercel = config.vercel_api.as_deref().unwrap_or(weft_adapter_vercel::API);
    let state = state.with_importer(VercelApi::at(vercel, trust));
    let state = match &config.posthog {
        Some(posthog) => {
            eprintln!(
                "product analytics go to PostHog at {}",
                weft_control_plane::egress::posthog_at(posthog)
            );
            state.with_analytics(PostHog::new(&posthog.host, &posthog.key, trust))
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
                trust,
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
            state.with_github(GitHubOAuth::at(
                &app.client_id,
                &app.client_secret,
                &urls.web,
                &urls.api,
                trust,
            ))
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
async fn bill<S: Stores>(state: AppState<S>, config: &Config, trust: &Trust) -> anyhow::Result<AppState<S>> {
    let Some(stripe) = &config.stripe else {
        eprintln!("billing is off: nothing is charged, asked for or refused (set WEFT_STRIPE_* to bill)");
        return Ok(state);
    };
    let client = weft_adapter_stripe::Stripe::at(&stripe.api, &stripe.secret_key, &stripe.price, trust);
    let client = std::sync::Arc::new(client);
    let state = state.with_stripe(client, &stripe.webhook_secret, &stripe.price);
    let checked = match state.plan() {
        Some(plan) => plan.price_is_the_plan().await,
        None => Ok(true),
    };
    match checked {
        Ok(true) => eprintln!(
            "teams are billed through Stripe at {}: $5.00 a month with 2 servers, $3.00 for each after; Stripe's \
             webhook is {}/v1/webhooks/stripe, and must send {}",
            stripe.price,
            config.public_url,
            weft_control_plane::billing::STRIPE_EVENTS.join(", ")
        ),
        Ok(false) => anyhow::bail!(
            "WEFT_STRIPE_PRICE {} is not the plan: make it a licensed price charged every month, graduated, the first 2 \
             units for a flat $5.00 and each after for $3.00 (decision 0087)",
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
fn check_reputation<S: Stores>(state: AppState<S>, config: &Config, trust: &Trust) -> AppState<S> {
    let Some(web_risk) = &config.web_risk else {
        eprintln!("apps' addresses are not checked against Web Risk (set WEFT_WEB_RISK_KEY to check them)");
        return state;
    };
    let api = web_risk.api.as_deref();
    eprintln!(
        "each production's address is checked with Web Risk at {}",
        api.unwrap_or("webrisk.googleapis.com")
    );
    let client = WebRisk::at(api.unwrap_or(weft_adapter_webrisk::API), &web_risk.key, trust);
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

async fn serve<S: Stores>(
    state: AppState<S>,
    config: &Config,
    trust: &Trust,
    telemetry: Events,
    logs: Option<(tracing::Level, Kept)>,
) -> anyhow::Result<()> {
    let (state, relay) =
        mail(check_domains(check_reputation(bill(state, config, trust).await?, config, trust))?)?;
    let env = |key: &str| std::env::var(key).ok();
    let proxies = weft_control_plane::visitors::trusted_proxies(env).map_err(anyhow::Error::msg)?;
    eprintln!("{}", weft_control_plane::visitors::said(&proxies));
    let state = state.with_trusted_proxies(proxies);
    eprintln!("{}", weft_control_plane::egress::said(config, relay.as_deref(), &env));
    eprintln!("{}", weft_control_plane::cookie_reach::said(config));
    eprintln!("{}", weft_control_plane::release_key::said());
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
    let (state, logs) = weft_control_plane::server_lines::beside(state, logs);
    let asked_to_stop = signalled();
    let listener = tokio::net::TcpListener::bind(config.listen).await?;
    eprintln!("weft control plane on http://{}", listener.local_addr()?);
    if config.agent_token.is_none() {
        eprintln!("servers' agents call in with their own keys; set WEFT_AGENT_TOKEN to start one by hand");
    }
    let probe = weft_control_plane::uptime::probe(std::env::var("WEFT_UPTIME_VIA").ok().as_deref())
        .map_err(anyhow::Error::msg)?;
    let mut loops = Loops::of(&state, probe);
    weft_control_plane::telemetry::start(&state, telemetry, &mut loops);
    if let Some(posthog) = &config.posthog {
        for (name, kept) in logs {
            let posthog = PostHog::new(&posthog.host, &posthog.key, trust);
            loops.start(name, weft_control_plane::posthog_logs::send_on(kept, posthog));
        }
    }
    let mut name_server = publish_names(&state, config, env, &mut loops).await?;
    let (claims, changes) = (state.clone(), state.changes.clone());
    let (stopped, how) = tokio::sync::oneshot::channel();
    let stopping = async move {
        let ended = tokio::select! {
            () = asked_to_stop => None,
            ended = loops.first_ended() => Some(ended),
            ended = name_server.first_ended() => Some(ended),
        };
        if ended.is_none() {
            eprintln!("weft control plane stopping: answering what is in flight");
        }
        // Requests are still taken meanwhile, so a loop that finishes its work keeps nobody waiting.
        loops.finish().await;
        claims.answer_claims();
        // Names are answered for as long as anything is.
        drop(stopped.send((ended, name_server)));
    };
    weft_control_plane::serving::serve_until_told(listener, router(state), stopping, &changes).await;
    if let Ok((Some(ended), _)) = how.await {
        // What runs the control plane starts it again once it ends: one that served on without the loop never was.
        anyhow::bail!("{ended}, so the control plane stops, to be started again");
    }
    Ok(())
}
