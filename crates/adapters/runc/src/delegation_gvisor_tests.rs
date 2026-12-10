//! The same under gVisor (decision 0107): the unit's `nobody` starts runsc inside the namespaces its pasta made, as an
//! installed agent does, and the container is held to its limits in a cgroup of the unit's, which the agent's user
//! owns and so raises in place by writing its files, as `held_to::update` does where runsc has no `update`.

use std::os::unix::fs::MetadataExt;

use super::*;
use crate::isolation::{Joined, Joins, connect};

/// `words`, run as `nobody`: as the agent's user runs them.
fn as_nobody(words: &[String]) -> Vec<String> {
    ["setpriv", "--reuid=65534", "--regid=65534", "--clear-groups", "--"]
        .iter()
        .map(|word| (*word).to_owned())
        .chain(words.iter().cloned())
        .collect()
}

#[test]
fn holds_the_containers_of_an_agent_that_is_not_root_to_their_limits_under_gvisor() {
    let name = format!("weft-test-delegation-gvisor-{}.service", std::process::id());
    let base = format!("/system.slice/{name}");
    let dir = TempDir::new("delegation-gvisor");
    let spec = sleeping(dir.path());
    let id = spec.id.clone();

    // The bundle and the command an agent running as `nobody`, handed the unit's cgroup, writes and runs under gVisor.
    let engine = crate::with_runsc::not_root::engine();
    let mut runtime =
        RuncRuntime::with_engine(dir.path().join("run"), "/weft-tests/delegation-gvisor", engine).unwrap();
    runtime.host.root = false;
    (runtime.host.uid, runtime.host.gid) = NOBODY;
    runtime.host.open_files = Some(1024);
    runtime.oci.rootless = true;
    runtime.cgroups = Ok(base.clone());
    crate::with_runsc::not_root::as_its_own_user(&mut runtime);
    runtime.prepare(&spec).unwrap();
    // Its network, as such an agent makes one: pasta as `nobody`, runsc started inside its namespaces.
    let made = connect(&runtime.bundle(&id), NOBODY, (true, true), &Default::default()).unwrap();
    let _network = Network(runtime.bundle(&id));
    let joined = Joined { joins: Joins::StartedInside, ..made };
    runtime.write_config(&spec, Some(&joined)).unwrap();
    for folder in [dir.path(), spec.build.as_path()] {
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let run_dir = dir.path().join("run");
    run("chown", &["-R", "65534:65534", &run_dir.to_string_lossy()]);

    let command = runtime.run_command(&spec, Some(&joined));
    let started: Vec<String> = std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|word| word.to_string_lossy().into_owned())
        .collect();
    let runsc = |args: &[&str]| -> Vec<String> {
        let words = runtime.oci.words().into_iter().map(|word| word.to_string_lossy().into_owned());
        as_nobody(&words.chain(args.iter().map(|arg| (*arg).to_owned())).collect::<Vec<_>>())
    };
    let state = run_dir.join("state");
    let log = run_dir.join("unit.log");
    let unit = start(&name, &base, &started, &log, runsc(&["delete", "--force", &id]));

    let group = folder(Path::new(ROOT), &format!("{base}/{id}"));
    let listed = || {
        let words = runsc(&["list", "--format", "json"]);
        let out = Command::new(&words[0]).args(&words[1..]).output();
        out.map(|out| String::from_utf8_lossy(&out.stdout).into_owned()).unwrap_or_default()
    };
    let diagnose = || format!("{}\nrunsc list: {}", diagnosis(&name, &base, &id, &state, &log), listed());
    eventually_or("the container runs", &mut || listed().contains("\"running\""), diagnose);
    for (file, value) in held_by(spec.limits) {
        assert_eq!(read(&group.join(file)), value, "{file}\n{}", diagnose());
    }
    // What runs the app is in it: gVisor's sandbox, whose kernel runs the app's processes.
    assert!(!read(&group.join("cgroup.procs")).is_empty(), "{}", diagnose());

    // The agent's user owns it, and raises it in place by writing its files, as `held_to::update` does.
    assert_eq!(std::fs::metadata(group.join("memory.max")).unwrap().uid(), NOBODY.0, "{}", diagnose());
    let raised = AppLimits::for_environment(EnvTarget::Production);
    let writes = held_by(raised)
        .iter()
        .map(|(file, value)| format!("echo '{value}' >'{}'", group.join(file).display()))
        .collect::<Vec<_>>()
        .join(" && ");
    let raise = as_nobody(&["sh".to_owned(), "-c".to_owned(), writes]);
    run(&raise[0], &raise[1..].iter().map(String::as_str).collect::<Vec<_>>());
    for (file, value) in held_by(raised) {
        assert_eq!(read(&group.join(file)), value, "{file}\n{}", diagnose());
    }
    drop(unit);
}
