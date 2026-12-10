use weft_domain::EnvTarget;
use weft_ports::ProcessCalls;

use super::*;

fn spec() -> ProcessSpec {
    ProcessSpec {
        id: "prj_1.rev_1.web".to_owned(),
        command: "node server.js".to_owned(),
        build: PathBuf::from("/var/lib/weft/builds/prj_1/rev_1"),
        dir: PathBuf::from("/var/lib/weft/builds/prj_1/rev_1/apps/web"),
        env: vec![
            ("PORT".to_owned(), "41234".to_owned()),
            ("DATABASE_URL".to_owned(), "postgres://db".to_owned()),
        ],
        limits: AppLimits::for_environment(EnvTarget::Preview),
        image: None,
        toolchain: Vec::new(),
        calls: None,
    }
}

fn host(root: bool) -> Host {
    Host {
        root,
        uid: if root { 0 } else { 998 },
        gid: if root { 0 } else { 998 },
        delegated: Err("not handed one".to_owned()),
        swap: true,
        layout: vec![
            Layout::Folder(PathBuf::from("/usr")),
            Layout::Link { name: PathBuf::from("/bin"), target: PathBuf::from("usr/bin") },
        ],
        etc: vec![PathBuf::from("/etc/resolv.conf"), PathBuf::from("/etc/ssl/certs")],
        open_files: Some(if root { 1_048_576 } else { 20_000 }),
        tools: vec![PathBuf::from("/opt/node22")],
    }
}

fn made(root: bool, cgroup: Option<&str>) -> Value {
    let passed = [("LANG".to_owned(), "C.UTF-8".to_owned())];
    made_from(&spec(), &host(root), &passed, cgroup)
}

fn made_from(spec: &ProcessSpec, host: &Host, passed: &[(String, String)], cgroup: Option<&str>) -> Value {
    let root = host.root;
    let certificates = [PathBuf::from("/opt/corp/ca.pem")];
    let launch = Launch {
        spec,
        host,
        cgroup: cgroup.map(str::to_owned),
        user: if root { (998, 998) } else { (0, 0) },
        passed,
        certificates: &certificates,
        output: Path::new("/var/lib/weft/run/prj_1.rev_1.web.log"),
        criu: Path::new("/var/lib/weft/run/bundles/prj_1.rev_1.web/criu.conf"),
        gvisor: false,
        network: None,
    };
    config(&launch, Path::new("/var/lib/weft/run/bundles/prj_1.rev_1.web/rootfs"))
}

fn mounts(config: &Value) -> Vec<(String, String, Vec<String>)> {
    config["mounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            let options = m["options"]
                .as_array()
                .map_or_else(Vec::new, |all| all.iter().map(|o| o.as_str().unwrap().to_owned()).collect());
            (m["destination"].as_str().unwrap().to_owned(), m["source"].as_str().unwrap().to_owned(), options)
        })
        .collect()
}

#[test]
fn shows_the_app_its_builds_toolchain_read_only_and_first_on_its_path() {
    let node = PathBuf::from("/var/lib/weft/toolchains/node/20.18.1");
    let pnpm = PathBuf::from("/var/lib/weft/toolchains/pnpm/9.15.0");
    let (spec, host) = (ProcessSpec { toolchain: vec![pnpm.clone(), node.clone()], ..spec() }, host(true));
    let launch = Launch {
        spec: &spec,
        host: &host,
        cgroup: None,
        user: (998, 998),
        passed: &[],
        certificates: &[],
        output: Path::new("/var/lib/weft/run/prj_1.rev_1.web.log"),
        criu: Path::new("/var/lib/weft/run/bundles/prj_1.rev_1.web/criu.conf"),
        gvisor: false,
        network: None,
    };
    let config = config(&launch, Path::new("/var/lib/weft/run/bundles/prj_1.rev_1.web/rootfs"));
    let found = mounts(&config);
    for folder in [&node, &pnpm] {
        let mount =
            found.iter().find(|(destination, ..)| Path::new(destination) == folder.as_path()).unwrap();
        assert_eq!(Path::new(&mount.1), folder.as_path());
        assert!(mount.2.contains(&"ro".to_owned()), "{mount:?}");
    }
    let env: Vec<&str> =
        config["process"]["env"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
    let path = env.iter().find(|v| v.starts_with("PATH=")).unwrap();
    let wanted = "PATH=/var/lib/weft/toolchains/pnpm/9.15.0/bin:/var/lib/weft/toolchains/node/20.18.1/bin:/opt/node22/bin:";
    assert!(path.starts_with(wanted), "{path}");
}

#[test]
fn shows_the_app_its_own_build_and_nothing_else_of_the_agents() {
    let config = made(true, Some("/weft/prj_1.rev_1.web"));
    let sources: Vec<String> = mounts(&config).into_iter().map(|(_, source, _)| source).collect();
    for hidden in
        ["/etc", "/etc/weft", "/var", "/var/lib/weft", "/var/lib/weft/builds/prj_1", "/root", "/home"]
    {
        assert!(!sources.iter().any(|s| s == hidden), "{hidden} is shown");
    }
    assert!(!sources.iter().any(|s| s.starts_with("/etc/weft")), "the agent's token is shown");
    assert!(sources.contains(&"/var/lib/weft/builds/prj_1/rev_1".to_owned()));
    assert_eq!(config["root"]["readonly"], true);
    assert_eq!(config["process"]["cwd"], "/weft/build/apps/web");
}

#[test]
fn sees_its_build_at_one_path_and_at_the_servers_for_a_revision_built_before() {
    let mut spec = spec();
    let preload = "--import=\"/var/lib/weft/builds/prj_1/rev_1/apps/web/.weft/functions-preload.mjs\"";
    spec.env.push(("NODE_OPTIONS".to_owned(), preload.to_owned()));
    spec.env.push(("ELSEWHERE".to_owned(), "/var/lib/weft/builds/prj_1/rev_10".to_owned()));
    let host = host(true);
    let launch = Launch {
        spec: &spec,
        host: &host,
        cgroup: None,
        user: (998, 998),
        passed: &[],
        certificates: &[],
        output: Path::new("/var/lib/weft/run/prj_1.rev_1.web.log"),
        criu: Path::new("/var/lib/weft/run/bundles/prj_1.rev_1.web/criu.conf"),
        gvisor: false,
        network: None,
    };
    let config = config(&launch, Path::new("/var/lib/weft/run/bundles/prj_1.rev_1.web/rootfs"));
    let shown = mounts(&config);
    for at in ["/weft/build", "/var/lib/weft/builds/prj_1/rev_1"] {
        let (_, source, options) = shown.iter().find(|(destination, ..)| destination == at).unwrap();
        assert_eq!(source, "/var/lib/weft/builds/prj_1/rev_1", "{at}");
        assert!(options.contains(&"rw".to_owned()), "{at}: {options:?}");
    }
    let env: Vec<&str> =
        config["process"]["env"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
    assert!(
        env.contains(&"NODE_OPTIONS=--import=\"/weft/build/apps/web/.weft/functions-preload.mjs\""),
        "{env:?}"
    );
    assert!(env.contains(&"ELSEWHERE=/var/lib/weft/builds/prj_1/rev_10"), "{env:?}");
    assert!(env.contains(&"DATABASE_URL=postgres://db"), "{env:?}");
}

#[test]
fn may_write_only_to_its_build_its_own_scratch_space_and_its_own_output() {
    let mounts = mounts(&made(true, None));
    let writable: Vec<&str> = mounts
        .iter()
        .filter(|(_, _, options)| !options.iter().any(|o| o == "ro"))
        .map(|(destination, _, _)| destination.as_str())
        .collect();
    let build = "/var/lib/weft/builds/prj_1/rev_1";
    assert_eq!(
        writable,
        ["/proc", "/dev", "/dev/pts", "/dev/shm", "/dev/mqueue", "/tmp", OUTPUT, build, "/weft/build"]
    );
    let output = mounts.iter().find(|(destination, _, _)| destination == OUTPUT).unwrap();
    assert_eq!(
        output.1, "/var/lib/weft/run/prj_1.rev_1.web.log",
        "its own output file, and nothing beside it"
    );
}

#[test]
fn sees_the_systems_programs_and_the_certificates_it_is_pointed_at_read_only() {
    let shown = mounts(&made(true, None));
    for path in ["/usr", "/etc/resolv.conf", "/etc/ssl/certs", "/opt/corp/ca.pem", "/opt/node22"] {
        let (_, _, options) = shown.iter().find(|(d, _, _)| d == path).unwrap();
        assert!(options.contains(&"ro".to_owned()), "{path} is writable");
    }
    assert!(!shown.iter().any(|(d, _, _)| d == "/bin"), "a link is made in the root, not bound");
}

/// In a user namespace the kernel refuses a remount that would drop a flag the file's own mount has, and runc before
/// 1.2 (Debian 13's) remounts a read-only bind with only the flags it is given: Debian 13's `/etc/resolv.conf` is on
/// `/run`, mounted `noexec`, so a rootless container that did not ask for it was never made, and apps ran as plain
/// processes. What a container only reads is shown `noexec`; its programs are not.
#[test]
fn shows_the_files_it_only_reads_noexec_and_its_programs_not() {
    for root in [true, false] {
        let shown = mounts(&made(root, None));
        let options = |path: &str| shown.iter().find(|(d, _, _)| d == path).unwrap().2.clone();
        for path in ["/etc/resolv.conf", "/etc/ssl/certs", "/opt/corp/ca.pem"] {
            assert!(options(path).contains(&"noexec".to_owned()), "{path}: {:?}", options(path));
        }
        for path in ["/usr", "/opt/node22"] {
            assert!(!options(path).contains(&"noexec".to_owned()), "{path}: {:?}", options(path));
        }
    }
}

#[test]
fn runs_its_command_with_its_own_variables_and_none_of_the_agents() {
    let config = made(true, None);
    let env: Vec<&str> =
        config["process"]["env"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    assert_eq!(
        env,
        [
            "PATH=/opt/node22/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
            "HOME=/tmp",
            "TMPDIR=/tmp",
            "LANG=C.UTF-8",
            "PORT=41234",
            "DATABASE_URL=postgres://db",
            "WEFT_PROCESS=prj_1.rev_1.web",
        ]
    );
    let args = config["process"]["args"].as_array().unwrap();
    assert_eq!(
        args.last().unwrap(),
        "node server.js",
        "the command is an argument, never pasted into a script"
    );
}

/// An app calls its team's others as `http://<project>.internal` (decision 0167): never through a proxy the agent passes
/// on, which could not reach them.
#[test]
fn never_sends_an_apps_calls_to_its_teams_others_through_a_proxy() {
    let passed = [("HTTP_PROXY".to_owned(), "http://127.0.0.1:3128".to_owned())];
    let config = made_from(&spec(), &host(true), &passed, None);
    let env: Vec<&str> =
        config["process"]["env"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    for said in ["HTTP_PROXY=http://127.0.0.1:3128", "NO_PROXY=.internal", "no_proxy=.internal"] {
        assert!(env.contains(&said), "{said} in {env:?}");
    }
}

#[test]
fn shows_an_app_that_calls_its_teams_others_the_agents_hosts_file_in_place_of_the_servers() {
    let mut host = host(true);
    host.etc.push(PathBuf::from("/etc/hosts"));
    let mut caller = spec();
    caller.calls = Some(ProcessCalls { port: 21901, hosts: PathBuf::from("/var/lib/weft/calls-hosts") });
    let shown = |spec: &ProcessSpec| {
        let mounts = mounts(&made_from(spec, &host, &[], None));
        mounts.into_iter().filter(|(at, _, _)| at == "/etc/hosts").collect::<Vec<_>>()
    };
    let calls = shown(&caller);
    assert_eq!(calls.len(), 1, "one file at /etc/hosts: {calls:?}");
    assert_eq!(calls[0].1, "/var/lib/weft/calls-hosts");
    assert!(calls[0].2.contains(&"ro".to_owned()), "read-only: {calls:?}");
    let alone = shown(&spec());
    assert_eq!(alone.len(), 1);
    assert_eq!(alone[0].1, "/etc/hosts", "an app with no calls sees the server's");
    assert_ne!(fingerprint(&caller), fingerprint(&spec()), "a snapshot is held to the file it was shown");
    let mut elsewhere = caller.clone();
    elsewhere.calls = Some(ProcessCalls { port: 21902, hosts: PathBuf::from("/var/lib/weft/calls-hosts") });
    assert_eq!(fingerprint(&caller), fingerprint(&elsewhere), "its caller port is outside the container");
}

#[test]
fn gives_the_app_no_capabilities_no_new_privileges_and_an_unprivileged_user() {
    let config = made(true, None);
    for set in ["bounding", "effective", "permitted", "inheritable", "ambient"] {
        assert_eq!(config["process"]["capabilities"][set], json!([]), "{set}");
    }
    assert_eq!(config["process"]["noNewPrivileges"], true);
    let open = json!([{"type": "RLIMIT_NOFILE", "hard": 65_536, "soft": 65_536}]);
    assert_eq!(config["process"]["rlimits"], open);
    assert_eq!(config["process"]["user"], json!({"uid": 998, "gid": 998}));
    let namespaces: Vec<&str> = config["linux"]["namespaces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["type"].as_str().unwrap())
        .collect();
    assert_eq!(namespaces, ["pid", "ipc", "uts", "mount", "cgroup"], "the server's network, for the router");
}

#[test]
fn holds_the_app_to_its_limits_in_its_cgroup() {
    let config = made(true, Some("/weft/prj_1.rev_1.web"));
    assert_eq!(config["linux"]["cgroupsPath"], "/weft/prj_1.rev_1.web");
    let resources = &config["linux"]["resources"];
    let bytes = AppLimits::for_environment(EnvTarget::Preview).memory_mb * 1024 * 1024;
    assert_eq!(resources["memory"], json!({"limit": bytes, "swap": bytes}));
    assert_eq!(resources["cpu"], json!({"quota": 50_000, "period": 100_000}), "half a core");
    assert_eq!(resources["pids"], json!({"limit": 256}));
    assert_eq!(resources["devices"], json!([{"allow": false, "access": "rwm"}]));
}

#[test]
fn counts_swap_in_the_memory_limit_only_where_the_kernel_counts_it() {
    let limits = AppLimits::for_environment(EnvTarget::Production);
    assert_eq!(resources(limits, false)["memory"], json!({"limit": 512 * 1024 * 1024}));
    assert_eq!(
        update_flags(limits, false),
        ["--memory", "536870912", "--cpu-quota", "100000", "--cpu-period", "100000", "--pids-limit", "1024"]
    );
    assert!(update_flags(limits, true).contains(&"--memory-swap".to_owned()));
}

#[test]
fn a_container_without_a_cgroup_has_no_limits_to_hold() {
    let config = made(true, None);
    assert!(config["linux"].get("cgroupsPath").is_none());
    assert!(config["linux"].get("resources").is_none());
}

#[test]
fn a_rootless_container_maps_its_root_to_the_agents_own_user() {
    let config = made(false, None);
    assert_eq!(config["linux"]["uidMappings"], json!([{"containerID": 0, "hostID": 998, "size": 1}]));
    assert_eq!(config["linux"]["gidMappings"], json!([{"containerID": 0, "hostID": 998, "size": 1}]));
    let namespaces = config["linux"]["namespaces"].as_array().unwrap();
    assert!(namespaces.contains(&json!({"type": "user"})));
    let open = json!([{"type": "RLIMIT_NOFILE", "hard": 20_000, "soft": 20_000}]);
    assert_eq!(config["process"]["rlimits"], open, "never more than the agent's own hard limit");
}

#[test]
fn shares_no_mount_with_the_server_so_criu_can_save_them_all() {
    // runc's default makes each mount a replica of the server's, which CRIU refuses to save ("unreachable
    // sharing") where the server's mounts are shared, as systemd makes them.
    assert_eq!(made(true, None)["linux"]["rootfsPropagation"], "rprivate");
    assert_eq!(made(false, None)["linux"]["rootfsPropagation"], "rprivate");
}

#[test]
fn shows_sys_without_what_the_server_mounts_under_it_where_it_can() {
    let sys = |root: bool| {
        let config = made(root, None);
        let mounts = config["mounts"].as_array().unwrap().clone();
        mounts.into_iter().find(|m| m["destination"] == "/sys").unwrap()["options"][0].clone()
    };
    assert_eq!(sys(true), "bind", "configfs and the like under the server's /sys, which CRIU cannot save");
    assert_eq!(sys(false), "rbind", "a user namespace may not bind a folder without what covers it");
}

#[test]
fn denies_io_uring_which_criu_cannot_save() {
    for root in [true, false] {
        let seccomp = &made(root, None)["linux"]["seccomp"];
        assert_eq!(seccomp["defaultAction"], "SCMP_ACT_ALLOW");
        assert_eq!(
            seccomp["syscalls"][0]["names"],
            json!(["io_uring_setup", "io_uring_enter", "io_uring_register"])
        );
        assert_eq!(
            (&seccomp["syscalls"][0]["action"], &seccomp["syscalls"][0]["errnoRet"]),
            (&json!("SCMP_ACT_ERRNO"), &json!(38))
        );
    }
}

#[test]
fn names_the_file_criu_reads_its_options_from_in_its_bundle() {
    assert_eq!(
        made(true, None)["annotations"]["org.criu.config"],
        "/var/lib/weft/run/bundles/prj_1.rev_1.web/criu.conf"
    );
}
