use super::*;
use crate::connect::Arch;

fn release(version: &str, lts: Option<&str>) -> NodeRelease {
    NodeRelease { version: Version::parse(version).unwrap(), lts: lts.map(str::to_owned) }
}

fn published() -> Vec<NodeRelease> {
    vec![
        release("18.20.5", Some("Hydrogen")),
        release("20.18.1", Some("Iron")),
        release("21.7.3", None),
        release("22.11.0", Some("Jod")),
        release("23.3.0", None),
        // Newer LTS lines than the default: an unpinned project must stay on Node 22, never these.
        release("24.11.1", Some("Krypton")),
        release("26.15.1", Some("Neón")),
    ]
}

fn chosen(ask: &str, from: &'static str) -> Result<String, String> {
    let ask = NodeAsk::parse(ask, from).unwrap();
    choose_node(&published(), Some(&ask)).map(|v| v.to_string())
}

#[test]
fn chooses_node_22_lts_when_nothing_is_asked_even_when_newer_lts_lines_exist() {
    assert_eq!(choose_node(&published(), None), Ok(Version::new(22, 11, 0)));
    assert_ne!(choose_node(&published(), None).unwrap().major, 26);
    assert_ne!(choose_node(&published(), None).unwrap().major, 24);
}

#[test]
fn prefers_an_lts_release_within_the_range_to_a_newer_one_that_is_not() {
    assert_eq!(chosen(">=18", "engines.node"), Ok("26.15.1".to_owned()));
    assert_eq!(chosen("20.x", "engines.node"), Ok("20.18.1".to_owned()));
    assert_eq!(chosen("22", "engines.node"), Ok("22.11.0".to_owned()));
}

#[test]
fn takes_the_newest_release_in_a_range_with_no_lts_release() {
    assert_eq!(chosen("23", ".nvmrc"), Ok("23.3.0".to_owned()));
    assert_eq!(chosen("node", ".nvmrc"), Ok("26.15.1".to_owned()));
}

#[test]
fn reads_lts_codenames_as_nvm_does() {
    assert_eq!(chosen("lts/*", ".nvmrc"), Ok("26.15.1".to_owned()));
    assert_eq!(chosen("lts/iron", ".nvmrc"), Ok("20.18.1".to_owned()));
    assert_eq!(chosen("LTS/Hydrogen", ".nvmrc"), Ok("18.20.5".to_owned()));
}

#[test]
fn says_when_no_node_22_lts_release_is_published() {
    let only_newer = vec![release("24.11.1", Some("Krypton")), release("26.15.1", Some("Neón"))];
    assert_eq!(choose_node(&only_newer, None), Err("No Node 22 LTS release is published".to_owned()));
}

#[test]
fn says_what_was_asked_and_where_when_no_release_matches() {
    assert_eq!(
        chosen("15.99", "engines.node"),
        Err("No Node release matches 15.99 (engines.node)".to_owned())
    );
    assert_eq!(chosen("lts/argon", ".nvmrc"), Err("No Node release matches lts/argon (.nvmrc)".to_owned()));
}

#[test]
fn asks_again_for_exactly_the_version_a_build_chose() {
    let again = NodeAsk::exactly(Version::new(20, 18, 1));
    assert_eq!(choose_node(&published(), Some(&again)), Ok(Version::new(20, 18, 1)));
    assert_eq!(again.only(), Some(Version::new(20, 18, 1)));
    assert_eq!(NodeAsk::parse("20", ".nvmrc").unwrap().only(), None);
    assert_eq!(NodeAsk::parse("lts/iron", ".nvmrc").unwrap().only(), None);
}

#[test]
fn reads_package_manager_as_corepack_writes_it() {
    let pnpm = ManagerAsk::from_package_manager(
        "pnpm@9.15.0+sha512.76e2379760a4328ec4415815bcd6628dee727af3779aaa4c914e3944156c4299",
    )
    .unwrap();
    assert_eq!(pnpm.tool, ManagerTool::Pnpm);
    assert_eq!(pnpm.version, Some(Version::new(9, 15, 0)));
    assert!(pnpm.hash.as_deref().is_some_and(|hash| hash.starts_with("sha512.")));
    assert_eq!(ManagerAsk::from_package_manager("yarn@1.22.22").unwrap().tool, ManagerTool::Yarn);
    assert_eq!(ManagerAsk::from_package_manager("yarn@4.5.3").unwrap().tool, ManagerTool::YarnBerry);
    assert_eq!(ManagerAsk::from_package_manager("bun@1.1.38").unwrap().tool, ManagerTool::Bun);
    assert_eq!(ManagerAsk::from_package_manager("npm@10.9.0"), None);
    assert_eq!(ManagerAsk::from_package_manager("pnpm@latest"), None);
    assert_eq!(ManagerAsk::from_package_manager("pnpm"), None);
}

#[test]
fn asks_for_the_pnpm_a_lockfile_s_version_was_written_by_as_vercel_does() {
    assert_eq!(pnpm_for_lockfile("5.3"), Some(6));
    assert_eq!(pnpm_for_lockfile("5.4"), Some(7));
    assert_eq!(pnpm_for_lockfile("'6.0'"), Some(8));
    assert_eq!(pnpm_for_lockfile("6.1"), Some(8));
    assert_eq!(pnpm_for_lockfile("'7.0'"), Some(9));
    // pnpm 9 to 12 all write 9.0; Vercel builds a project made since February 2025 with pnpm 10.
    assert_eq!(pnpm_for_lockfile(" '9.0' "), Some(10));
    assert_eq!(pnpm_for_lockfile("\"9.0\""), Some(10));
    assert_eq!(pnpm_for_lockfile("10.0"), None);
    assert_eq!(pnpm_for_lockfile("five"), None);
}

#[test]
fn says_what_it_fetches_in_words() {
    assert_eq!(ManagerAsk::from_package_manager("pnpm@9.15.0").unwrap().wanted(), "pnpm 9.15.0");
    assert_eq!(ManagerAsk::newest_of(ManagerTool::Pnpm, 10).wanted(), "pnpm 10");
    assert_eq!(ManagerAsk::latest(ManagerTool::Bun).wanted(), "Bun");
}

#[test]
fn names_each_package_managers_package_on_the_registry() {
    assert_eq!(ManagerTool::Pnpm.package(Arch::X86_64, false), "pnpm");
    assert_eq!(ManagerTool::YarnBerry.package(Arch::X86_64, false), "@yarnpkg/cli-dist");
    assert_eq!(ManagerTool::Bun.package(Arch::X86_64, false), "@oven/bun-linux-x64");
    assert_eq!(ManagerTool::Bun.package(Arch::X86_64, true), "@oven/bun-linux-x64-baseline");
    assert_eq!(ManagerTool::Bun.package(Arch::Aarch64, true), "@oven/bun-linux-aarch64");
}

#[test]
fn names_the_package_holding_pnpms_program_for_each_kind_of_server_and_none_for_the_others() {
    assert_eq!(ManagerTool::Pnpm.native(Arch::X86_64), Some("@pnpm/exe.linux-x64"));
    assert_eq!(ManagerTool::Pnpm.native(Arch::Aarch64), Some("@pnpm/exe.linux-arm64"));
    for tool in [ManagerTool::Yarn, ManagerTool::YarnBerry, ManagerTool::Bun] {
        assert_eq!(tool.native(Arch::X86_64), None, "{tool:?}");
    }
}

#[test]
fn says_a_toolchain_as_a_deployment_shows_it() {
    let npm = Toolchain { node: Version::new(22, 11, 0), manager: None, bun: None, program: None };
    assert_eq!(npm.to_string(), "Node 22.11.0 with npm");
    let pnpm = ManagerVersion { tool: ManagerTool::Pnpm, version: Version::new(9, 15, 0) };
    assert_eq!(Toolchain { manager: Some(pnpm), ..npm }.to_string(), "Node 22.11.0 with pnpm 9.15.0");
}

#[test]
fn keeps_says_and_asks_again_for_the_site_program_a_build_ran_with() {
    use crate::site_program::{ProgramVersion, SiteProgram};
    let zola = ProgramVersion { program: SiteProgram::Zola, version: Version::new(0, 19, 1) };
    let ran = Toolchain { node: Version::new(22, 11, 0), manager: None, bun: None, program: Some(zola) };
    assert_eq!(ran.to_string(), "Node 22.11.0 with npm and Zola 0.19.1");
    let json = serde_json::to_value(ran).unwrap();
    assert_eq!(json["program"], serde_json::json!({ "program": "zola", "version": "0.19.1" }));
    assert_eq!(serde_json::from_value::<Toolchain>(json).unwrap(), ran);
    let again = ran.ask().program.unwrap();
    assert_eq!((again.program, again.version), (SiteProgram::Zola, Some(Version::new(0, 19, 1))));
    // What a build recorded before Weft fetched site programs still reads, with none.
    let before: Toolchain = serde_json::from_value(serde_json::json!({"node": "22.11.0"})).unwrap();
    assert_eq!((before.program, before.ask().program), (None, None));
}

#[test]
fn keeps_a_toolchain_as_plain_json() {
    let pnpm = ManagerVersion { tool: ManagerTool::YarnBerry, version: Version::new(4, 5, 3) };
    let toolchain =
        Toolchain { node: Version::new(20, 18, 1), manager: Some(pnpm), bun: None, program: None };
    let json = serde_json::to_value(toolchain).unwrap();
    assert_eq!(
        json,
        serde_json::json!({"node": "20.18.1", "manager": {"tool": "yarn-berry", "version": "4.5.3"}})
    );
    assert_eq!(serde_json::from_value::<Toolchain>(json).unwrap(), toolchain);
    let ask = toolchain.ask();
    assert_eq!(ask.node, Some(NodeAsk::exactly(Version::new(20, 18, 1))));
    assert_eq!(ask.manager.and_then(|m| m.version), Some(Version::new(4, 5, 3)));
}

#[test]
fn keeps_says_and_asks_again_for_the_bun_an_app_runs_on_beside_its_package_manager() {
    let pnpm = ManagerVersion { tool: ManagerTool::Pnpm, version: Version::new(9, 15, 0) };
    let ran = Toolchain {
        node: Version::new(22, 11, 0),
        manager: Some(pnpm),
        bun: Some(Version::new(1, 3, 4)),
        program: None,
    };
    assert_eq!(ran.to_string(), "Node 22.11.0 with pnpm 9.15.0 and Bun 1.3.4");
    let json = serde_json::to_value(ran).unwrap();
    assert_eq!(json["bun"], "1.3.4");
    assert_eq!(serde_json::from_value::<Toolchain>(json).unwrap(), ran);
    let bun = ran.ask().bun.unwrap();
    assert_eq!((bun.tool, bun.version), (ManagerTool::Bun, Some(Version::new(1, 3, 4))));
    // What a build recorded before Bun could run an app still reads, as one that runs on Node.
    let before: Toolchain = serde_json::from_value(serde_json::json!({"node": "22.11.0"})).unwrap();
    assert_eq!((before.bun, before.ask().bun), (None, None));
}

#[test]
fn reads_the_package_manager_a_command_runs_first_and_none_for_npm() {
    for (command, tool) in [
        ("pnpm install", Some(ManagerTool::Pnpm)),
        ("cd ../.. && pnpm install --frozen-lockfile", Some(ManagerTool::Pnpm)),
        ("CI=1 NODE_ENV=production pnpm run build", Some(ManagerTool::Pnpm)),
        ("npx turbo build; pnpx next build", Some(ManagerTool::Pnpm)),
        ("echo $(yarn --version)", Some(ManagerTool::Yarn)),
        ("./node_modules/.bin/next build || /usr/local/bin/bun run build", Some(ManagerTool::Bun)),
        ("env FOO=1 yarn build && pnpm test", Some(ManagerTool::Yarn)),
        ("npm install", None),
        ("echo 'build with pnpm'", None),
        ("npm run build && node --max-old-space-size=4096 server.js", None),
        ("", None),
    ] {
        assert_eq!(called_manager(command), tool, "{command}");
    }
}
