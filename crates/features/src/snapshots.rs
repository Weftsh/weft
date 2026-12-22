//! Snapshots (decision 0122): what the `weft` command prints and what the API answers, held whole by insta, so a
//! change to either shows in review as a change to a file under `snapshots/`. A tour of the commands a person meets
//! first runs against the real control plane with its clock and ids in memory, then every read the contract offers
//! on a project is asked of the API itself. After a change meant to change them:
//! `INSTA_UPDATE=always cargo nextest run -p weft-features snapshots`, then read the diff.

use crate::world::{Outcome, TOKEN, Weft};

/// When the tour's commands run: five minutes after the control plane's clock starts (`ManualClock::at(1_000)`), so a
/// command that says how long ago something was says the same every day.
const NOW_MS: u64 = 301_000;

/// The tour: a snapshot's name and the command line it holds.
const TOUR: &[(&str, &str)] = &[
    ("projects_create", "weft projects create shop --repo acme/shop"),
    ("projects_create_another", "weft projects create blog --repo acme/blog"),
    ("projects_create_taken", "weft projects create shop --repo acme/shop"),
    ("projects_list", "weft projects list"),
    ("projects_list_json", "weft projects list --json"),
    ("projects_get", "weft projects get shop"),
    ("projects_get_unknown", "weft projects get nope"),
    ("env_set", "weft env set shop API_URL https://api.shop.example"),
    ("env_list", "weft env list shop"),
    ("domains_add", "weft domains add shop www.shop.example"),
    ("domains_list", "weft domains list shop"),
    ("deploy_dry_run", "weft deploy shop --dry-run"),
    ("deploy", "weft deploy shop"),
    ("deploy_preview", "weft deploy shop --branch feature/login"),
    ("deployments_list", "weft deployments list shop"),
    ("deployments_list_json", "weft deployments list shop --json"),
    ("bypass_create", "weft bypass create shop"),
    ("tokens_create", "weft tokens create --name claude --project shop"),
    ("tokens_list", "weft tokens list"),
    ("servers_connect", "weft servers connect 203.0.113.10"),
    ("servers_list", "weft servers list"),
    ("firewall_block", "weft firewall block shop 203.0.113.0/24"),
    ("firewall_show", "weft firewall show shop"),
    ("access_show", "weft access show shop"),
    ("activity", "weft activity"),
    ("whoami", "weft whoami"),
    ("storage_show", "weft storage show"),
    ("not_a_command", "weft deploys shop"),
];

#[test]
fn what_the_cli_prints_and_the_api_answers_matches_their_snapshots() {
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let mut written = Vec::new();
    let mut settings = insta::Settings::clone_current();
    settings.set_prepend_module_to_snapshot(false);
    settings.set_omit_expression(true);
    settings.bind(|| {
        runtime.block_on(async {
            let mut world = Weft::default();
            crate::steps::projects::start_control_plane(&mut world, false, false).await;
            let api = world.api.clone().unwrap();
            for (name, command) in TOUR {
                let outcome = weft_at(&api, command).await;
                let name = format!("cli_{name}");
                insta::assert_snapshot!(name.clone(), steady(&api, &said(command, &outcome)));
                written.push(name);
            }
            for path in reads() {
                let (status, body) = get(&api, &path).await;
                let name = format!("api_{}", path.trim_start_matches("/v1/").replace(['/', '-'], "_"));
                insta::assert_snapshot!(name.clone(), steady(&api, &format!("GET {path}\n{status}\n{body}")));
                written.push(name);
            }
        });
    });
    // A snapshot no step writes any more goes with it, so the folder holds only what the tour says.
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/src/snapshots");
    let left: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|file| file.ends_with(".snap"))
        .filter(|file| !written.iter().any(|name| *file == format!("{name}.snap")))
        .collect();
    assert!(left.is_empty(), "snapshots nothing writes any more: {left:?}");
}

/// Every read the contract offers on the whole team or on one project, the project being `shop`.
fn reads() -> Vec<String> {
    weft_contracts::OPERATIONS
        .iter()
        .filter(|op| op.method == weft_contracts::Method::Get)
        .filter(|op| op.path.replace("{name}", "").chars().all(|c| c != '{'))
        .map(|op| op.path.replace("{name}", "shop"))
        .collect()
}

/// A command line run as a shell runs it, at [`NOW_MS`].
async fn weft_at(api: &str, command: &str) -> Outcome {
    let argv = crate::steps::projects::split(command);
    let api = api.to_owned();
    tokio::task::spawn_blocking(move || {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let env = |key: &str| match key {
            "WEFT_API_URL" => Some(api.clone()),
            "WEFT_TOKEN" => Some(TOKEN.to_owned()),
            _ => None,
        };
        let open = |_: &str| -> Result<Box<dyn std::io::Read + Send>, String> {
            Err("no router in the tour".to_owned())
        };
        let code = weft_cli::run_at(NOW_MS, argv, env, &mut &b""[..], &mut out, &mut err, &open);
        Outcome {
            code,
            stdout: String::from_utf8_lossy(&out).into(),
            stderr: String::from_utf8_lossy(&err).into(),
        }
    })
    .await
    .unwrap()
}

/// What a command said, as a terminal shows it.
fn said(command: &str, outcome: &Outcome) -> String {
    let stream = |text: &str| if text.is_empty() { "(nothing)\n".to_owned() } else { text.to_owned() };
    format!(
        "$ {command}\nexit {}\n--- stdout\n{}--- stderr\n{}",
        outcome.code,
        stream(&outcome.stdout),
        stream(&outcome.stderr)
    )
}

/// The API's answer to a GET with the operator's token: its status and its body, JSON laid out to read.
async fn get(api: &str, path: &str) -> (u16, String) {
    let url = format!("{api}{path}");
    tokio::task::spawn_blocking(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
        let mut answer = agent.get(&url).header("Authorization", &format!("Bearer {TOKEN}")).call().unwrap();
        let status = answer.status().as_u16();
        let text = answer.body_mut().read_to_string().unwrap();
        let body = serde_json::from_str::<serde_json::Value>(&text)
            .map_or(text, |json| serde_json::to_string_pretty(&json).unwrap());
        (status, body)
    })
    .await
    .unwrap()
}

/// What is held of `text`: the control plane's port, which the system chooses, and every secret made from the
/// system's randomness (tokens shown once, a server's public key), each written as what it is.
fn steady(api: &str, text: &str) -> String {
    let host = api.trim_start_matches("http://");
    let mut text = text.replace(host, "127.0.0.1:<port>");
    for (prefix, shown) in RANDOM {
        text = hide_after(&text, prefix, shown);
    }
    text
}

/// What starts each secret the system's randomness makes, and what is written after it in its place.
const RANDOM: &[(&str, &str)] =
    &[("wbt_", "<random>"), ("wft_", "<random>"), ("ssh-ed25519 ", "<public key>")];

/// `text` with the run of token characters after each `prefix` written as `shown`.
fn hide_after(text: &str, prefix: &str, shown: &str) -> String {
    let mut held = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(prefix) {
        let (before, after) = rest.split_at(at + prefix.len());
        held.push_str(before);
        held.push_str(shown);
        let end =
            after.find(|c: char| !(c.is_ascii_alphanumeric() || "_.+/=-".contains(c))).unwrap_or(after.len());
        rest = &after[end..];
    }
    held.push_str(rest);
    held
}

#[test]
fn writes_each_secret_the_system_made_as_what_it_is() {
    let said = "token wbt_4430cf.d5 shown\n'ssh-ed25519 AAAAC3Nz+a/b= weft@srv_10' wft_x";
    assert_eq!(
        steady("http://127.0.0.1:1", said),
        "token wbt_<random> shown\n'ssh-ed25519 <public key> weft@srv_10' wft_<random>"
    );
}
