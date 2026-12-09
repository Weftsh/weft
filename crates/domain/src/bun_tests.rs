use super::*;
use crate::deploy_spec::{BuildSettings, ConfigKind, Service};
use crate::preset::Preset;
use crate::toolchain::{NodeAsk, ToolchainAsk};

fn web(command: &str) -> Service {
    Service { name: "web".to_owned(), command: command.to_owned(), kind: ServiceKind::Web }
}

/// A server made for Vercel, as detection found it: `engines.node`, `packageManager` and `engines.bun` as given.
fn server(node: Option<&str>, manager: Option<ManagerAsk>, engines_bun: Option<u64>) -> Preset {
    let node = node.map(|text| NodeAsk::parse(text, "engines.node").unwrap());
    Preset {
        build: BuildSettings {
            install_command: Some("npm install".to_owned()),
            framework: Some("express".to_owned()),
            toolchain_ask: Some(ToolchainAsk { node, manager, bun: None, program: None }),
            bun: engines_bun,
            ..BuildSettings::default()
        },
        services: vec![web("node .weft/server-host.mjs src/index.ts")],
        warnings: Vec::new(),
    }
}

/// `vercel.json`, with `bunVersion` when given, filled in by `preset`.
fn deployed(bun_version: Option<u64>, preset: Preset) -> DeploySpec {
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    spec.build.bun = bun_version;
    spec.fill_from(preset);
    spec
}

fn command(spec: &DeploySpec) -> &str {
    spec.web().map_or("", |web| web.command.as_str())
}

fn fetched_bun(spec: &DeploySpec) -> Option<ManagerAsk> {
    spec.build.toolchain_ask.as_ref().and_then(|ask| ask.bun.clone())
}

fn keys(spec: &DeploySpec) -> Vec<(String, String)> {
    spec.warnings.iter().map(|w| (w.file.clone(), w.key.clone())).collect()
}

#[test]
fn reads_a_bun_version_as_vercel_does() {
    for text in ["1.x", "1", "^1.2", ">=1", "1.4.x", "*"] {
        assert_eq!(bun_major(text), Ok(1), "{text}");
    }
    for text in ["2.x", "<1", "^0.8"] {
        let error = bun_major(text).unwrap_err();
        assert_eq!(error, format!("`{text}` allows no release of Bun 1, the only Bun Vercel and Weft run"));
    }
    let error = bun_major("latest").unwrap_err();
    assert!(error.contains("is not a version range npm reads"), "{error}");
}

#[test]
fn runs_a_server_made_for_vercel_on_bun_fetched_beside_npm() {
    let spec = deployed(Some(1), server(None, None, None));
    assert_eq!(command(&spec), "bun .weft/server-host.mjs src/index.ts");
    assert_eq!(fetched_bun(&spec), Some(ManagerAsk::latest(ManagerTool::Bun)));
    let manager = spec.build.toolchain_ask.as_ref().and_then(|ask| ask.manager.clone());
    assert_eq!(manager, None, "npm installs it still: the `bun` that starts it is not its package manager");
    assert_eq!(spec.build.bun, Some(1));
    assert!(spec.warnings.is_empty(), "{:?}", spec.warnings);
    let json = serde_json::to_value(&spec).unwrap();
    assert_eq!(json["build"]["bun"], 1, "kept with the revision");
}

#[test]
fn runs_the_server_nitro_builds_on_bun_as_nitros_vercel_preset_does() {
    let mut nitro = server(None, None, None);
    nitro.build.framework = Some("nitro".to_owned());
    nitro.services = vec![web("node .output/server/index.mjs")];
    let spec = deployed(Some(1), nitro);
    assert_eq!(command(&spec), "bun .output/server/index.mjs");
    assert_eq!(fetched_bun(&spec), Some(ManagerAsk::latest(ManagerTool::Bun)));
    assert!(spec.warnings.is_empty(), "{:?}", spec.warnings);
    let mut elsewhere = server(None, None, None);
    elsewhere.services = vec![web("node .output/server/index.mjs --inspect")];
    let spec = deployed(Some(1), elsewhere);
    assert_eq!(
        command(&spec),
        "node .output/server/index.mjs --inspect",
        "only Nitro's server as it builds it"
    );
}

#[test]
fn uses_bun_the_package_manager_where_the_repository_names_it() {
    let bun = ManagerAsk::from_package_manager("bun@1.3.4");
    let spec = deployed(Some(1), server(None, bun, None));
    assert_eq!(command(&spec), "bun .weft/server-host.mjs src/index.ts");
    assert_eq!(fetched_bun(&spec), None, "its program is already there");
}

#[test]
fn runs_on_bun_for_engines_bun_alone() {
    let spec = deployed(None, server(None, None, Some(1)));
    assert_eq!(command(&spec), "bun .weft/server-host.mjs src/index.ts");
    assert_eq!(fetched_bun(&spec), Some(ManagerAsk::latest(ManagerTool::Bun)));
}

#[test]
fn engines_node_wins_over_bun_version_alone_as_on_vercel() {
    let spec = deployed(Some(1), server(Some("22.x"), None, None));
    assert_eq!(command(&spec), "node .weft/server-host.mjs src/index.ts");
    assert_eq!((fetched_bun(&spec), spec.build.bun), (None, None));
    assert_eq!(keys(&spec), [("vercel.json".to_owned(), "bunVersion".to_owned())]);
    let json = serde_json::to_value(&spec).unwrap();
    assert!(json["build"].get("bun").is_none(), "{json}");
}

#[test]
fn engines_naming_both_run_node_unless_bun_version_asks_for_bun() {
    let node_and_bun = || server(Some("22.x"), None, Some(1));
    let spec = deployed(None, node_and_bun());
    assert_eq!(command(&spec), "node .weft/server-host.mjs src/index.ts");
    assert_eq!(keys(&spec), [("package.json".to_owned(), "engines.bun".to_owned())]);

    let spec = deployed(Some(1), node_and_bun());
    assert_eq!(command(&spec), "bun .weft/server-host.mjs src/index.ts");
    assert!(spec.warnings.is_empty(), "{:?}", spec.warnings);
}

#[test]
fn says_what_still_runs_as_written_where_bun_is_asked_of_another_app() {
    let mut next = server(None, None, None);
    next.services = vec![web("npm run start")];
    let spec = deployed(Some(1), next);
    assert_eq!(command(&spec), "npm run start");
    assert_eq!((fetched_bun(&spec), spec.build.bun), (None, None));
    let warning = spec.warnings.first().unwrap();
    assert_eq!((warning.file.as_str(), warning.key.as_str()), ("vercel.json", "bunVersion"));
    assert!(warning.message.contains("`npm run start` runs as it is written"), "{}", warning.message);

    let mut files = server(None, None, Some(1));
    files.services = Vec::new();
    files.build.output_directory = Some("dist".to_owned());
    let mut spec = deployed(None, files);
    assert!(spec.warnings.is_empty(), "nothing is said before api/ is read: its functions may run on Bun");
    spec.settle_bun();
    let warning = spec.warnings.first().unwrap();
    assert_eq!((warning.file.as_str(), warning.key.as_str()), ("package.json", "engines.bun"));
    assert!(warning.message.contains("serves its files"), "{}", warning.message);
    assert_eq!((fetched_bun(&spec), spec.build.bun, spec.build.bun_from_engines), (None, None, false));
}

#[test]
fn runs_the_functions_in_api_on_bun_once_they_are_found() {
    let mut files = server(None, None, None);
    files.services = Vec::new();
    let mut spec = deployed(Some(1), files);
    spec.services.push(web(crate::API_HOST_COMMAND));
    spec.settle_bun();
    assert_eq!(command(&spec), crate::API_HOST_BUN_COMMAND);
    assert_eq!(fetched_bun(&spec), Some(ManagerAsk::latest(ManagerTool::Bun)));
    assert_eq!(spec.build.bun, Some(1));
    assert!(spec.warnings.is_empty(), "{:?}", spec.warnings);

    let bun = ManagerAsk::from_package_manager("bun@1.3.4");
    let mut files = server(None, bun, None);
    files.services = Vec::new();
    let mut spec = deployed(Some(1), files);
    spec.services.push(web(crate::API_HOST_COMMAND));
    spec.settle_bun();
    assert_eq!(command(&spec), crate::API_HOST_BUN_COMMAND);
    assert_eq!(fetched_bun(&spec), None, "Bun is its package manager: its program is already there");
}

#[test]
fn leaves_a_server_it_runs_on_bun_as_it_is_once_api_is_read() {
    let mut spec = deployed(Some(1), server(None, None, None));
    spec.settle_bun();
    assert_eq!(command(&spec), "bun .weft/server-host.mjs src/index.ts");
    assert_eq!(fetched_bun(&spec), Some(ManagerAsk::latest(ManagerTool::Bun)));
    assert!(spec.warnings.is_empty(), "{:?}", spec.warnings);
}

#[test]
fn runs_on_node_where_nothing_asks_for_bun() {
    let spec = deployed(None, server(Some("22.x"), None, None));
    assert_eq!(command(&spec), "node .weft/server-host.mjs src/index.ts");
    assert_eq!((fetched_bun(&spec), spec.build.bun), (None, None));
    assert!(spec.warnings.is_empty());
}

/// A build output with a Node function and one its `.vc-config.json` gives to Bun, served by the host on Node, as
/// read once its build ran: a word that it serves only files was given before.
fn mixed_output() -> DeploySpec {
    let mut spec = DeploySpec::empty(ConfigKind::BuildOutput);
    spec.output = Some(crate::BuildOutput {
        functions: vec!["fn".to_owned(), "api/runtime".to_owned()],
        bun: vec!["api/runtime".to_owned()],
        ..crate::BuildOutput::default()
    });
    spec.services.push(web(crate::OUTPUT_HOST_COMMAND));
    spec.warn("vercel.json", "bunVersion", &format!("{RUNS}; {SERVES_FILES}"));
    spec.warn("vercel.json", "regions", "not applied");
    spec
}

#[test]
fn fetches_bun_for_the_functions_a_build_output_gives_to_it_and_takes_back_the_word_on_files() {
    let mut spec = mixed_output();
    spec.settle_bun();
    assert_eq!(fetched_bun(&spec), Some(ManagerAsk::latest(ManagerTool::Bun)));
    assert_eq!(command(&spec), crate::OUTPUT_HOST_COMMAND, "its Node function keeps the host on Node");
    let keys: Vec<&str> = spec.warnings.iter().map(|warning| warning.key.as_str()).collect();
    assert_eq!(keys, ["regions"], "its build left functions that run on Bun");

    let mut node = mixed_output();
    node.output.as_mut().unwrap().bun.clear();
    node.settle_bun();
    assert_eq!((fetched_bun(&node), node.warnings.len()), (None, 2), "nothing of it asks for Bun");

    let mut own = mixed_output();
    own.services = vec![web("node server.js")];
    own.settle_bun();
    assert_eq!(fetched_bun(&own), None, "a process of its own runs its functions, not Weft's host");
}

#[test]
fn fetches_after_the_build_only_the_bun_its_runtime_lacks() {
    use crate::toolchain::{ManagerVersion, Toolchain};
    use crate::version_range::Version;
    let mut spec = mixed_output();
    assert_eq!(spec.bun_to_fetch(), None, "nothing asks for Bun until the output is settled");
    spec.settle_bun();
    let asked = spec.build.toolchain_ask.clone();
    assert_eq!(spec.bun_to_fetch(), asked, "a build that ran on nothing: Node's newest LTS release, and Bun");

    // npm, which comes with Node.
    let ran = Toolchain { node: Version::new(22, 11, 0), manager: None, bun: None, program: None };
    spec.build.toolchain = Some(ran);
    let ask = spec.bun_to_fetch().unwrap();
    assert_eq!(ask.node, ran.ask().node, "exactly the Node it ran on");
    assert_eq!(ask.manager, ran.ask().manager);
    assert_eq!(ask.bun, Some(ManagerAsk::latest(ManagerTool::Bun)));

    spec.build.toolchain = Some(Toolchain { bun: Some(Version::new(1, 3, 4)), ..ran });
    assert_eq!(spec.bun_to_fetch(), None, "it ran on Bun beside npm already");
    let bun = ManagerVersion { tool: ManagerTool::Bun, version: Version::new(1, 3, 4) };
    spec.build.toolchain = Some(Toolchain { manager: Some(bun), ..ran });
    assert_eq!(spec.bun_to_fetch(), None, "Bun is its package manager");
}
