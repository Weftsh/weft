//! `projects.feature`: the CLI against a real control plane on a local port.

use clap::CommandFactory;
use cucumber::{given, then, when};
use weft_adapter_fakes::{
    ManualClock, MemoryAccounts, MemoryBypass, MemoryDeployments, MemoryDomains, MemoryEnv, MemoryJobs,
    MemoryLogs, MemoryProjects, MemoryServers, SequentialIds, TestSealer,
};
use weft_contracts::OPERATIONS;
use weft_control_plane::{AppState, Config, InMemory, StoreSet};

use crate::world::{AGENT_TOKEN, Outcome, TOKEN, WEBHOOK_SECRET, Weft};

#[given("the control plane is running")]
async fn the_control_plane_is_running(world: &mut Weft) {
    start_control_plane(world, false, false).await;
}

#[given("the control plane is running with GitHub sign-in")]
async fn the_control_plane_is_running_with_sign_in(world: &mut Weft) {
    start_control_plane(world, true, false).await;
}

#[given("the control plane is running with GitHub sign-in, open to sign-up")]
async fn the_control_plane_is_open_to_sign_up(world: &mut Weft) {
    start_control_plane(world, true, true).await;
}

pub(crate) async fn start_control_plane(world: &mut Weft, sign_in: bool, open_sign_up: bool) {
    let listener = super::down::listener();
    let address = listener.local_addr().unwrap();
    let mut config = config(address, open_sign_up);
    config.abuse = world.abuse;
    if let Some(platform) = &world.platform {
        config.platform_domain.clone_from(platform);
    }
    if let Some(release) = &world.release {
        config.release_version.clone_from(release);
        let published = super::taking::Published::new();
        config.releases_url = published.url();
        world.published = Some(published);
    }
    let clock = std::sync::Arc::new(ManualClock::at(1_000));
    world.clock = Some(std::sync::Arc::clone(&clock));
    // The real HMAC, so the scenarios sign deliveries exactly as GitHub does.
    let mut state = AppState::<InMemory>::new(
        in_memory_stores(),
        SequentialIds::default(),
        clock,
        TestSealer::default(),
        &config,
        &Default::default(),
    )
    .with_github_webhook(weft_adapter_crypto::HmacSha256::new(WEBHOOK_SECRET));
    let vercel = std::sync::Arc::new(weft_adapter_fakes::FakeHost::default());
    world.vercel = Some(std::sync::Arc::clone(&vercel));
    state = state.with_importer(vercel);
    // Pull requests on a GitHub in memory, which the scenarios open and read the comments of: commented with the
    // operator's token, or, with Weft's GitHub App, with its installations' tokens alone (decision 0092).
    let pull_requests = std::sync::Arc::new(weft_adapter_fakes::FakePullRequests::default());
    world.pull_requests = Some(std::sync::Arc::clone(&pull_requests));
    if world.github_app.is_none() {
        state = state.with_pull_requests(pull_requests);
    }
    state = with_clouds_and_shell(world, state);
    if sign_in {
        let github = std::sync::Arc::new(weft_adapter_fakes::FakeGitHub::default());
        world.github = Some(std::sync::Arc::clone(&github));
        state = state.with_github(github);
    }
    let state = with_hosted_parts(world, state);
    world.serving = Some(super::down::serve(listener, state.clone()));
    world.api = Some(format!("http://{address}"));
    world.control_plane = Some(Box::new(state));
}

/// Every in-memory store the features control plane holds, including outbound webhooks (decision 0209).
fn in_memory_stores() -> StoreSet<InMemory> {
    let (projects, env) = (MemoryProjects::default(), MemoryEnv::default());
    let deployments = MemoryDeployments::beside(&projects);
    let activity = weft_adapter_fakes::MemoryActivity::default();
    let servers = MemoryServers::beside(&activity);
    let marketplace = weft_adapter_fakes::MemoryMarketplace::beside(&projects, &env, &activity, &servers);
    (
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
    )
}

/// Cloud accounts and SSH for the features control plane.
fn with_clouds_and_shell(world: &mut Weft, mut state: AppState<InMemory>) -> AppState<InMemory> {
    // Every cloud is one account in memory, which the token `provider-token` may use, offering each provider's size
    // in some of that provider's own regions (decision 0171).
    let cloud = weft_adapter_fakes::FakeCloud::for_token("provider-token")
        .offering(weft_domain::CloudKind::DigitalOcean.size(), &["ams3", "fra1", "nyc1"])
        .offering(weft_domain::CloudKind::Hetzner.size(), &["fsn1", "hel1", "nbg1"])
        .offering(weft_domain::CloudKind::Vultr.size(), &["ams", "ewr", "fra"])
        // Sizes a team may pick instead, each where the provider has it.
        .offering("cx32", &["fsn1", "hel1", "nbg1"])
        .offering("cx42", &["nbg1"])
        .offering("s-4vcpu-8gb", &["ams3", "fra1", "nyc1"])
        .offering("vc2-4c-8gb", &["ams", "ewr", "fra"]);
    let cloud = std::sync::Arc::new(cloud);
    world.cloud = Some(std::sync::Arc::clone(&cloud));
    for kind in weft_domain::CloudKind::ALL {
        state = state.with_cloud(kind, std::sync::Arc::clone(&cloud));
    }
    // Keys the in-memory servers can check, so a scenario can add Weft's key to one.
    state.ssh_keys = std::sync::Arc::new(weft_adapter_fakes::TestSshKeys::default());
    let ssh = weft_adapter_fakes::FakeServers::default();
    world.ssh = Some(ssh.clone());
    state.with_shell(ssh)
}

/// What a scenario may hold of the control plane's outside world beyond the basics: Weft's GitHub App, Stripe, Web
/// Risk and teams' buckets, each in memory.
fn with_hosted_parts(world: &mut Weft, mut state: AppState<InMemory>) -> AppState<InMemory> {
    if let Some(app) = &world.github_app {
        state = state.with_github_app(
            std::sync::Arc::clone(&app.github),
            weft_adapter_fakes::MemoryInstallations::default(),
        );
        if let Some(pull_requests) = &world.pull_requests {
            state = state.with_app_pull_requests(std::sync::Arc::clone(pull_requests));
        }
    }
    if let Some(stripe) = &world.stripe {
        state = state.with_stripe(
            std::sync::Arc::clone(stripe),
            super::billing::SECRET,
            weft_adapter_fakes::PLAN_PRICE,
        );
    }
    if let Some(mailbox) = &world.mail {
        state = state.with_mailer(mailbox.mailer.clone());
    }
    let reputation = std::sync::Arc::new(weft_adapter_fakes::FakeReputation::default());
    world.reputation = Some(std::sync::Arc::clone(&reputation));
    state = state.with_reputation(reputation);
    let buckets = std::sync::Arc::new(weft_adapter_fakes::FakeBuckets::default());
    world.buckets = Some(std::sync::Arc::clone(&buckets));
    // DNS and HTTPS as custom domains are checked from outside, in memory (decision 0098).
    let resolver = std::sync::Arc::new(weft_adapter_fakes::MemoryResolver::default());
    let certificates = std::sync::Arc::new(weft_adapter_fakes::MemoryCertificates::default());
    world.resolver = Some(std::sync::Arc::clone(&resolver));
    world.certificates = Some(std::sync::Arc::clone(&certificates));
    let checking = weft_control_plane::domain_checks::DomainChecking::new(resolver, certificates, false);
    state.with_buckets(buckets).with_domain_checks(checking)
}

/// The control plane's settings for a scenario on `address`.
fn config(address: std::net::SocketAddr, open_sign_up: bool) -> Config {
    Config {
        listen: address,
        platform_domain: "weft.test".to_owned(),
        previews_domain: "preview.test".to_owned(),
        token: TOKEN.to_owned(),
        agent_token: Some(AGENT_TOKEN.to_owned()),
        database_url: None,
        secret_key: None,
        github_webhook_secret: Some(WEBHOOK_SECRET.to_owned()),
        public_url: format!("http://{address}"),
        mcp_url: None,
        github_app: None,
        weft_app: None,
        releases_url: "https://releases.weft.test".to_owned(),
        release_version: "0.1.0".to_owned(),
        freeze_previews_after: Some(900),
        posthog: None,
        github_token: None,
        dashboard_dir: None,
        cloud_apis: weft_control_plane::CloudApis::default(),
        vercel_api: None,
        open_sign_up,
        private_buckets: false,
        private_ssh: false,
        stripe: None,
        web_risk: None,
        preview_wildcard: true,
        demo: false,
        reviewer: None,
        abuse: Default::default(),
        github_urls: weft_control_plane::config::GitHubUrls::github_com(),
    }
}

#[when(regex = r"^I run `(.+)`$")]
async fn i_run(world: &mut Weft, command: String) {
    let outcome = weft(world, &command, TOKEN).await;
    world.history.push((command, outcome.clone()));
    world.last = Some(outcome);
}

#[given(regex = r"^I ran `([^`]+)`$")]
async fn i_ran(world: &mut Weft, command: String) {
    let outcome = weft(world, &command, TOKEN).await;
    assert_eq!(outcome.code, 0, "`{command}` failed: {}", outcome.stderr);
    world.history.push((command, outcome));
}

#[when(regex = r#"^I run `(.+)` with the token "(.+)"$"#)]
async fn i_run_with_token(world: &mut Weft, command: String, token: String) {
    world.last = Some(weft(world, &command, &token).await);
}

#[then("the command succeeds")]
fn the_command_succeeds(world: &mut Weft) {
    let last = world.last();
    assert_eq!(last.code, 0, "exit {}: {}", last.code, last.stderr);
}

#[then(expr = "the command fails with exit code {int}")]
fn the_command_fails_with(world: &mut Weft, code: i32) {
    assert_eq!(world.last().code, code, "{:?}", world.last());
}

#[then(expr = "it prints {string}")]
async fn it_prints(world: &mut Weft, text: String) {
    let text = super::hosts::scoped_text(world, &text).await;
    let last = world.last();
    assert!(
        last.stdout.contains(&text),
        "stdout lacks {text:?}: code={} stdout={:?} stderr={:?}",
        last.code,
        last.stdout,
        last.stderr
    );
}

/// Leaves `text` unscoped on purpose: scenarios that name an old free host (e.g. `shop.weft.test`) assert the
/// CLI never prints that form once hosts are scoped (decision 0195). Rewriting would turn the check into
/// "does not print the URL it just printed".
#[then(expr = "it does not print {string}")]
fn it_does_not_print(world: &mut Weft, text: String) {
    assert!(!world.last().stdout.contains(&text), "stdout has {text:?}: {}", world.last().stdout);
}

#[then(expr = "it fails with {string}")]
async fn it_fails_with(world: &mut Weft, text: String) {
    let text = super::hosts::scoped_text(world, &text).await;
    let last = world.last();
    assert_ne!(last.code, 0, "it did not fail: {}", last.stdout);
    assert!(last.stderr.contains(&text), "stderr lacks {text:?}: {}", last.stderr);
}

#[then(expr = "it says {string}")]
async fn it_says(world: &mut Weft, text: String) {
    let text = super::hosts::scoped_text(world, &text).await;
    assert!(world.last().stderr.contains(&text), "stderr lacks {text:?}: {}", world.last().stderr);
}

#[then(expr = "it prints JSON listing a project named {string}")]
fn it_prints_json_listing(world: &mut Weft, name: String) {
    let projects: Vec<serde_json::Value> = serde_json::from_str(&world.last().stdout).unwrap();
    assert!(projects.iter().any(|p| p["name"] == name.as_str()), "{projects:?}");
}

/// On a thread of its own, as every `weft` command line here runs: clap builds the whole command tree deep in the
/// stack, more than is left on the thread that polls every scenario (see "Known fixes").
#[then("every operation in the contract has a CLI command and an MCP tool name")]
async fn every_operation_has_every_surface(_world: &mut Weft) {
    tokio::task::spawn_blocking(|| {
        let cli = weft_cli::Cli::command();
        for op in OPERATIONS {
            assert!(weft_cli::command_for(&cli, op.cli).is_some(), "no `weft {}`", op.cli.join(" "));
            assert!(!op.mcp_tool.is_empty(), "{} has no MCP tool", op.id);
        }
    })
    .await
    .unwrap();
}

/// Runs a `weft` command line against the scenario's control plane, as a shell would.
pub(crate) async fn weft(world: &Weft, command: &str, token: &str) -> Outcome {
    weft_with(world, command, token, &[]).await
}

/// The same, with `extra` environment variables set (a provider's token, say).
pub(crate) async fn weft_with(world: &Weft, command: &str, token: &str, extra: &[(&str, &str)]) -> Outcome {
    weft_piped(world, command, token, extra, "").await
}

/// The same, with `piped` on its standard input, as `echo ... | weft ...` would give it.
pub(crate) async fn weft_piped(
    world: &Weft,
    command: &str,
    token: &str,
    extra: &[(&str, &str)],
    piped: &str,
) -> Outcome {
    let argv = split(command);
    let piped = piped.as_bytes().to_vec();
    let (api, token) = (world.api.clone(), token.to_owned());
    // Run in the scenario's folder when it has one, as a shell there would run it.
    let folder = world.folder.as_ref().map(|dir| dir.path().to_string_lossy().into_owned());
    let extra: Vec<(String, String)> =
        extra.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
    // A router's link (a whole log's) is read from the scenario's own router, whatever host it names.
    let open = super::whole_logs::opener(world.router.clone());
    // What a command says of how long ago something was goes by the clock the control plane goes by.
    let now = world.clock.as_ref().map(|clock| weft_ports::Clock::now(clock.as_ref()).as_millis());
    tokio::task::spawn_blocking(move || {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let env = move |key: &str| match key {
            "WEFT_API_URL" => api.clone(),
            "WEFT_TOKEN" => Some(token.clone()),
            other => extra
                .iter()
                .find(|(k, _)| k == other)
                .map(|(_, v)| v.clone())
                .or_else(|| folder.clone().filter(|_| other == "PWD")),
        };
        let mut piped = piped.as_slice();
        let code = match now {
            Some(now) => weft_cli::run_at(now, argv, env, &mut piped, &mut out, &mut err, &open),
            None => weft_cli::run_with(argv, env, &mut piped, &mut out, &mut err, &open),
        };
        Outcome {
            code,
            stdout: String::from_utf8_lossy(&out).into(),
            stderr: String::from_utf8_lossy(&err).into(),
        }
    })
    .await
    .unwrap()
}

/// Splits a command line on spaces, keeping "double-quoted words" together; `""` is an empty word.
pub(crate) fn split(command: &str) -> Vec<String> {
    let (mut words, mut word, mut quoted, mut started) = (Vec::new(), String::new(), false, false);
    for c in command.chars() {
        match c {
            '"' => (quoted, started) = (!quoted, true),
            ' ' if !quoted => {
                if started || !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                started = false;
            }
            _ => word.push(c),
        }
    }
    if started || !word.is_empty() {
        words.push(word);
    }
    words
}
