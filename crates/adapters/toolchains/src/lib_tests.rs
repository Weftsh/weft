use std::os::unix::fs::PermissionsExt;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use weft_domain::{ManagerAsk, ManagerVersion, NodeAsk, Version};
use weft_testkit::toolchains::{ProgramCheck, Published};
use weft_testkit::{TempDir, write_program};

use super::*;
use crate::mirror::{Checked, File, Mirror};

/// What a case keeps alive: the mirror's folder and the server's.
struct Held {
    mirror: Mirror,
    folder: TempDir,
    kept: TempDir,
}

fn script(says: &str) -> String {
    format!("#!/bin/sh\necho {says}\n")
}

/// The toolchains, keeping nothing yet, over a mirror publishing `published`: each Node a `bin/node` that says its
/// version, each package manager a program of its own name that says its version, and each Hugo or Zola release its
/// program, which says its release, checked as the case says.
fn make(published: &Published) -> (ServerToolchains, Held) {
    let folder = TempDir::new("toolchains-mirror");
    let kept = TempDir::new("toolchains-kept");
    let mut mirror = Mirror::new(folder.path()).unwrap();
    let toolchains = ServerToolchains::new(
        kept.path().join("toolchains"),
        Some(&mirror.node_dist()),
        &mirror.registry(),
        None,
    )
    .unwrap();
    let platform = toolchains.platform();
    for release in &published.node {
        let node = script(&format!("v{}", release.version));
        let files = [File { path: "bin/node", contents: node.as_bytes(), mode: 0o755 }];
        mirror.node(release.version, release.lts.as_deref(), platform, &files).unwrap();
    }
    for (n, manager) in published.managers.iter().enumerate() {
        let latest = !published.managers.iter().skip(n + 1).any(|later| later.tool == manager.tool);
        // Bun's package holds its program, as `bin/bun`; the others hold a script Node runs.
        let (program, mode) = match manager.tool {
            ManagerTool::Bun => ("bin/bun".to_owned(), 0o755),
            tool => (format!("bin/{}.cjs", tool.folder()), 0o644),
        };
        let says = script(&manager.version.to_string());
        let files = [File { path: &program, contents: says.as_bytes(), mode }];
        let package = manager.tool.package(toolchains.arch, toolchains.baseline);
        mirror
            .package(&package, manager.version, &[(manager.tool.folder(), &program)], &files, latest)
            .unwrap();
    }
    for version in &published.tampered {
        mirror.tamper_node(*version, platform).unwrap();
    }
    let mut pins = String::new();
    for program in &published.programs {
        let checked = match program.check {
            ProgramCheck::Sums => Checked::Sums,
            ProgramCheck::Digest => Checked::Digest,
            ProgramCheck::Pin => Checked::Pin,
            ProgramCheck::Nothing => Checked::Nothing,
        };
        let says = script(&program.release.to_string());
        let pin = mirror
            .program(program.release, toolchains.arch, says.as_bytes(), checked, program.tampered)
            .unwrap();
        pins.extend(pin.map(|line| format!("{line}\n")));
    }
    let toolchains = toolchains.with_github(&mirror.github_releases(), &mirror.github_api()).pinning(&pins);
    (toolchains, Held { mirror, folder, kept })
}

weft_testkit::toolchains_contract!(make);

fn nothing() -> ToolchainAsk {
    ToolchainAsk { node: None, manager: None, bun: None, program: None }
}

/// The turn of a test that starts programs, held from before it unpacks one. The toolchains unpack in this process, and
/// a program another test starts just then holds the file open until it runs itself: "Text file busy". Nothing but these
/// tests starts a program here.
fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

fn says(_turn: &MutexGuard<'static, ()>, program: &Path) -> String {
    let out = std::process::Command::new(program).output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

#[test]
fn keeps_node_whole_and_runnable_by_every_user() {
    let turn = turn();
    let (toolchains, _held) = make(&Published::usual());
    let provided = toolchains.provide(&nothing()).unwrap();
    let folder = &provided.parts[0].folder;
    assert_eq!(says(&turn, &folder.join("bin/node")), "v22.11.0");
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(folder), 0o755);
    assert_eq!(mode(&folder.join("bin/node")), 0o755);
    assert_eq!(std::fs::read_to_string(folder.join(".lts")).unwrap(), "Jod");
    let staging = std::fs::read_dir(folder.parent().unwrap()).unwrap().filter_map(Result::ok);
    let left: Vec<_> = staging.filter(|e| e.file_name().to_string_lossy().starts_with('.')).collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn links_a_package_managers_programs_into_its_bin() {
    let turn = turn();
    let (toolchains, _held) = make(&Published::usual());
    let ask = ToolchainAsk {
        node: None,
        manager: Some(ManagerAsk { tool: ManagerTool::Pnpm, version: None, major: None, hash: None }),
        bun: None,
        program: None,
    };
    let provided = toolchains.provide(&ask).unwrap();
    let pnpm = &provided.parts[1];
    assert_eq!(pnpm.name, "pnpm 9.15.0");
    assert_eq!(says(&turn, &pnpm.folder.join("bin/pnpm")), "9.15.0");
    assert_eq!(provided.folders(), [pnpm.folder.clone(), provided.parts[0].folder.clone()]);
}

#[test]
fn chooses_among_what_it_keeps_when_what_is_published_cannot_be_read() {
    let (toolchains, held) = make(&Published::usual());
    let ran = Toolchain {
        node: Version::new(20, 18, 1),
        manager: Some(ManagerVersion { tool: ManagerTool::Pnpm, version: Version::new(9, 15, 0) }),
        bun: None,
        program: None,
    };
    toolchains.provide(&ran.ask()).unwrap();
    toolchains.provide(&nothing()).unwrap();
    std::fs::remove_dir_all(held.folder.path()).unwrap();
    assert_eq!(toolchains.provide(&ran.ask()).unwrap().toolchain, ran);
    let lts = toolchains.provide(&nothing()).unwrap();
    assert_eq!((lts.toolchain.node, lts.parts[0].fetched_from.clone()), (Version::new(22, 11, 0), None));
    let latest = ManagerAsk { tool: ManagerTool::Pnpm, version: None, major: None, hash: None };
    let kept = toolchains
        .provide(&ToolchainAsk { node: None, manager: Some(latest), bun: None, program: None })
        .unwrap();
    assert_eq!(kept.toolchain.manager.map(|m| m.version), Some(Version::new(9, 15, 0)));
    let newer = ToolchainAsk {
        node: Some(NodeAsk::parse("23", ".nvmrc").unwrap()),
        manager: None,
        bun: None,
        program: None,
    };
    let refused = toolchains.provide(&newer).unwrap_err();
    assert!(refused.to_string().starts_with("could not fetch Node's list of releases: "), "{refused}");
}

#[test]
fn with_no_dist_runs_only_the_node_the_server_keeps() {
    let (fetched, held) = make(&Published::usual());
    fetched.provide(&nothing()).unwrap();
    let root = held.kept.path().join("toolchains");
    let offline = ServerToolchains::new(root, None, &held.mirror.registry(), None).unwrap();
    assert_eq!(offline.provide(&nothing()).unwrap().toolchain.node, Version::new(22, 11, 0));
    let refused = offline.provide(&ToolchainAsk {
        node: Some(NodeAsk::parse("20", ".nvmrc").unwrap()),
        manager: None,
        bun: None,
        program: None,
    });
    assert_eq!(
        refused.unwrap_err().to_string(),
        "No Node release matches 20 (.nvmrc) on this server, and WEFT_NODE_DIST is empty"
    );
}

#[test]
fn prunes_what_went_unused_for_a_month_and_folders_left_half_unpacked() {
    let (toolchains, held) = make(&Published::usual());
    let provided = toolchains.provide(&nothing()).unwrap();
    let month = Duration::from_secs(30 * 86_400);
    assert!(toolchains.prune(&[], month).unwrap().is_empty());
    let long_ago = SystemTime::now() - month - Duration::from_secs(60);
    let used = std::fs::File::options().write(true).open(provided.parts[0].folder.join(".used")).unwrap();
    used.set_modified(long_ago).unwrap();
    let half = held.kept.path().join("toolchains/node/.staging-20.18.1-1-1");
    std::fs::create_dir_all(&half).unwrap();
    std::fs::File::open(&half).unwrap().set_modified(long_ago).unwrap();
    assert_eq!(toolchains.prune(&[], month).unwrap(), ["Node 22.11.0"]);
    assert!(!provided.parts[0].folder.exists());
    assert!(!half.exists());
}

#[test]
fn refuses_a_package_whose_tarball_is_not_what_the_registry_says() {
    let (toolchains, held) = make(&Published::usual());
    let tarball = held.folder.path().join("registry/yarn/-/yarn-1.22.22.tgz");
    let mut bytes = std::fs::read(&tarball).unwrap();
    bytes.push(0);
    std::fs::write(&tarball, bytes).unwrap();
    let ask = ManagerAsk { tool: ManagerTool::Yarn, version: None, major: None, hash: None };
    let refused = toolchains
        .provide(&ToolchainAsk { node: None, manager: Some(ask), bun: None, program: None })
        .unwrap_err();
    assert_eq!(refused.to_string(), "yarn-1.22.22.tgz does not match the npm registry's integrity");
    assert!(!held.kept.path().join("toolchains/yarn/1.22.22").exists());
}

#[test]
fn takes_a_pin_to_the_tarball_or_for_yarn_berry_to_its_one_file() {
    let turn = turn();
    let (toolchains, held) = make(&Published::usual());
    let yarn = b"#!/bin/sh\necho 4.5.3\n";
    let files = [File { path: "bin/yarn.js", contents: yarn, mode: 0o644 }];
    let berry = ManagerTool::YarnBerry.package(toolchains.arch, false);
    let tarball =
        held.mirror.package(&berry, Version::new(4, 5, 3), &[("yarn", "bin/yarn.js")], &files, true).unwrap();
    let file = crate::packages::hashes(yarn).pop().unwrap();
    for pin in [tarball, file] {
        let kept = TempDir::new("toolchains-pin");
        let fresh = ServerToolchains::new(
            kept.path().to_path_buf(),
            Some(&held.mirror.node_dist()),
            &held.mirror.registry(),
            None,
        )
        .unwrap();
        let ask = ManagerAsk {
            tool: ManagerTool::YarnBerry,
            version: Some(Version::new(4, 5, 3)),
            major: None,
            hash: Some(pin.clone()),
        };
        let provided = fresh
            .provide(&ToolchainAsk { node: None, manager: Some(ask.clone()), bun: None, program: None })
            .unwrap();
        assert_eq!(says(&turn, &provided.parts[1].folder.join("bin/yarn")), "4.5.3");
        assert!(
            fresh.provide(&ToolchainAsk { node: None, manager: Some(ask), bun: None, program: None }).is_ok(),
            "kept, the pin {pin} still holds"
        );
    }
}

fn latest_pnpm() -> ToolchainAsk {
    ToolchainAsk {
        node: None,
        manager: Some(ManagerAsk { tool: ManagerTool::Pnpm, version: None, major: None, hash: None }),
        bun: None,
        program: None,
    }
}

/// pnpm 12.26.0 published as the registry has it, as pnpm's latest, its program saying its version.
fn publish_pnpm_12(mirror: &Mirror) {
    mirror.pnpm_from_12(Version::new(12, 26, 0), "#!/bin/sh\necho 12.26.0\n", true).unwrap();
}

#[test]
fn runs_pnpms_own_program_for_this_server_in_place_of_its_placeholders() {
    let turn = turn();
    let (toolchains, held) = make(&Published::usual());
    publish_pnpm_12(&held.mirror);
    let provided = toolchains.provide(&latest_pnpm()).unwrap();
    let pnpm = &provided.parts[1];
    assert_eq!(pnpm.name, "pnpm 12.26.0");
    for program in ["pnpm", "pn", "pnpx", "pnx"] {
        assert_eq!(says(&turn, &pnpm.folder.join("bin").join(program)), "12.26.0", "{program}");
    }
}

#[test]
fn refuses_a_pnpm_whose_program_is_not_what_the_registry_says() {
    let (toolchains, held) = make(&Published::usual());
    publish_pnpm_12(&held.mirror);
    let native = ManagerTool::Pnpm.native(toolchains.arch).unwrap();
    let file = format!("{}-12.26.0.tgz", native.rsplit('/').next().unwrap());
    let tarball = held.folder.path().join("registry").join(native.replace('/', "%2f")).join("-").join(&file);
    let mut bytes = std::fs::read(&tarball).unwrap();
    bytes.push(0);
    std::fs::write(&tarball, bytes).unwrap();
    let refused = toolchains.provide(&latest_pnpm()).unwrap_err();
    assert_eq!(refused.to_string(), format!("{file} does not match the npm registry's integrity"));
    assert!(!held.kept.path().join("toolchains/pnpm/12.26.0").exists());
}

#[test]
fn fetches_again_a_pnpm_kept_without_its_program() {
    let turn = turn();
    let (toolchains, held) = make(&Published::usual());
    publish_pnpm_12(&held.mirror);
    let pinned = ToolchainAsk {
        node: None,
        manager: Some(ManagerAsk {
            tool: ManagerTool::Pnpm,
            version: Some(Version::new(12, 26, 0)),
            major: None,
            hash: None,
        }),
        bun: None,
        program: None,
    };
    for ask in [latest_pnpm(), pinned] {
        let folder = toolchains.provide(&ask).unwrap().parts[1].folder.clone();
        // As a server kept it before Weft fetched pnpm's program: its own package alone, placeholders and all.
        std::fs::remove_dir_all(folder.join("package/node_modules")).unwrap();
        let placeholder = folder.join("package/pnpm");
        std::fs::remove_file(&placeholder).unwrap();
        write_program(&placeholder, "#!/bin/sh\nexit 1\n");
        let provided = toolchains.provide(&ask).unwrap();
        assert_eq!(says(&turn, &provided.parts[1].folder.join("bin/pnpm")), "12.26.0");
    }
}
