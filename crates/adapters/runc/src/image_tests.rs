use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use weft_domain::{AppLimits, EnvTarget, ImageConfig};
use weft_ports::{ImageProcess, ProcessSpec, Runtime};

use super::*;
use crate::host::{Host, Layout};

const ROOTFS: &str = "/var/lib/weft/builds/prj_1/rev_1/.weft-image/rootfs";

/// The pid of the process holding the namespaces made for the container (`network::connect`).
const HOLDER: u32 = 4242;

fn image() -> ImageProcess {
    let config = ImageConfig {
        entrypoint: vec!["docker-entrypoint.sh".to_owned()],
        cmd: vec!["node".to_owned(), "server.js".to_owned()],
        env: vec![
            ("NODE_VERSION".to_owned(), "22.11.0".to_owned()),
            ("DATABASE_URL".to_owned(), "from-the-image".to_owned()),
        ],
        working_dir: Some("/app".to_owned()),
        exposed_ports: vec![3000],
    };
    ImageProcess { rootfs: PathBuf::from(ROOTFS), config, port: 41234 }
}

fn spec() -> ProcessSpec {
    ProcessSpec {
        id: "prj_1.rev_1.web".to_owned(),
        command: String::new(),
        build: PathBuf::from("/var/lib/weft/builds/prj_1/rev_1"),
        dir: PathBuf::from("/var/lib/weft/builds/prj_1/rev_1"),
        env: vec![
            ("PORT".to_owned(), "41234".to_owned()),
            ("DATABASE_URL".to_owned(), "postgres://db".to_owned()),
        ],
        limits: AppLimits::for_environment(EnvTarget::Preview),
        image: Some(image()),
        toolchain: Vec::new(),
    }
}

fn host(root: bool) -> Host {
    Host {
        root,
        uid: if root { 0 } else { 998 },
        gid: if root { 0 } else { 998 },
        delegated: Err("not handed one".to_owned()),
        swap: true,
        layout: vec![Layout::Folder(PathBuf::from("/usr"))],
        etc: vec![PathBuf::from("/etc/resolv.conf"), PathBuf::from("/etc/ssl/certs")],
        open_files: Some(65_536),
        tools: vec![PathBuf::from("/opt/node22")],
    }
}

fn made(root: bool) -> Value {
    let (spec, host) = (spec(), host(root));
    let passed = [
        ("LANG".to_owned(), "C.UTF-8".to_owned()),
        ("HTTPS_PROXY".to_owned(), "http://127.0.0.1:3128".to_owned()),
    ];
    let certificates = [PathBuf::from("/opt/corp/ca.pem")];
    let launch = Launch {
        spec: &spec,
        host: &host,
        cgroup: Some("/weft/prj_1.rev_1.web".to_owned()),
        user: if root { (1001, 1001) } else { (0, 0) },
        passed: &passed,
        certificates: &certificates,
        output: Path::new("/var/lib/weft/run/prj_1.rev_1.web.log"),
        criu: Path::new("/var/lib/weft/run/bundles/prj_1.rev_1.web/criu.conf"),
        gvisor: false,
    };
    config(&launch, &image(), HOLDER)
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map_or_else(Vec::new, |all| all.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
}

#[test]
fn runs_the_images_own_command_in_its_own_folder_on_its_own_filesystem() {
    let config = made(true);
    assert_eq!(
        strings(&config["process"]["args"]),
        ["docker-entrypoint.sh", "node", "server.js"],
        "no shell"
    );
    assert_eq!(config["process"]["cwd"], "/app");
    assert_eq!((config["root"]["path"].as_str(), &config["root"]["readonly"]), (Some(ROOTFS), &json!(false)));
}

#[test]
fn is_root_only_inside_a_namespace_whose_root_is_the_apps_user_on_the_server() {
    for (root, user, on_server) in [(true, (1001, 1001), (1001, 1001)), (false, (0, 0), (998, 998))] {
        assert_eq!(super::on_server(&host(root), user), on_server, "rootful {root}");
        let config = made(root);
        assert_eq!(config["process"]["user"], json!({"uid": 0, "gid": 0}));
        assert_eq!(
            (config["linux"].get("uidMappings"), config["linux"].get("gidMappings")),
            (None, None),
            "the namespace it joins is mapped already (`network::maps`)"
        );
        let namespaces = config["linux"]["namespaces"].as_array().unwrap();
        let kinds: Vec<&str> = namespaces.iter().map(|ns| ns["type"].as_str().unwrap()).collect();
        for kind in ["user", "network", "pid", "mount"] {
            assert_eq!(
                kinds.iter().filter(|k| **k == kind).count(),
                1,
                "{kind} once, rootful {root}: {kinds:?}"
            );
        }
        let path = |kind: &str| namespaces.iter().find(|ns| ns["type"] == kind).map(|ns| ns["path"].clone());
        assert_eq!(path("user"), Some(json!(format!("/proc/{HOLDER}/ns/user"))));
        assert_eq!(path("network"), Some(json!(format!("/proc/{HOLDER}/ns/net"))));
        assert_eq!(path("pid"), Some(Value::Null), "its own processes");
        assert_eq!(
            config["process"]["capabilities"]["effective"],
            json!([]),
            "root of nothing: no capabilities"
        );
        assert_eq!(config["process"]["noNewPrivileges"], json!(true));
    }
}

#[test]
fn sees_nothing_of_the_servers_folders() {
    let config = made(true);
    let mounts = config["mounts"].as_array().unwrap();
    let destinations: Vec<&str> = mounts.iter().filter_map(|m| m["destination"].as_str()).collect();
    for hidden in [
        "/usr",
        "/etc/resolv.conf",
        "/etc/ssl/certs",
        "/opt/node22",
        "/opt/corp/ca.pem",
        "/var/lib/weft/builds/prj_1/rev_1",
    ] {
        assert!(!destinations.contains(&hidden), "{hidden} is shown: {destinations:?}");
    }
    assert!(!destinations.contains(&"/run/weft/output"), "its output is runc's, not a file shown inside");
    let tmp = mounts.iter().find(|m| m["destination"] == "/tmp").unwrap();
    assert_eq!(tmp["type"], "tmpfs", "a /tmp of its own, in memory, beside its replicas'");
    let sys = mounts.iter().find(|m| m["destination"] == "/sys").unwrap();
    assert!(strings(&sys["options"]).contains(&"ro".to_owned()));
    assert!(config.get("annotations").is_none(), "never snapshotted, so nothing for CRIU");
}

#[test]
fn inherits_a_raised_limit_on_open_files_rather_than_have_runc_set_it_from_outside() {
    assert!(made(true)["process"].get("rlimits").is_none());
    assert_eq!(open_files(&host(true), &spec()), Some(65_536), "the agent's own, 65,536 at most");
    let small = Host { open_files: Some(20_000), ..host(false) };
    assert_eq!(open_files(&small, &spec()), Some(20_000));
    assert_eq!(
        open_files(&host(true), &ProcessSpec { image: None, ..spec() }),
        None,
        "set in its config.json"
    );
}

#[test]
fn takes_the_images_variables_then_the_projects_and_says_the_port_inside() {
    let env = strings(&made(true)["process"]["env"]);
    let value =
        |key: &str| env.iter().find_map(|line| line.strip_prefix(&format!("{key}=")).map(str::to_owned));
    assert_eq!(value("NODE_VERSION").as_deref(), Some("22.11.0"));
    assert_eq!(value("DATABASE_URL").as_deref(), Some("postgres://db"), "the project's wins");
    assert_eq!(value("PORT").as_deref(), Some("3000"), "the port it listens on inside, not the server's");
    assert_eq!(value(MARK).as_deref(), Some("prj_1.rev_1.web"));
    assert!(value("PATH").is_some() && value("HOME").as_deref() == Some("/root"));
    assert_eq!((value("LANG"), value("HTTPS_PROXY")), (None, None), "none of the agent's own settings");
    assert_eq!(env.iter().filter(|line| line.starts_with("PORT=")).count(), 1);
}

#[test]
fn lets_the_app_listen_below_1024_in_its_own_network() {
    let config = made(false);
    assert_eq!(config["linux"]["sysctl"]["net.ipv4.ip_unprivileged_port_start"], "0");
}

#[test]
fn gives_the_image_the_files_every_container_has_without_following_its_links() {
    let dir = weft_testkit::TempDir::new("image-prepare");
    let rootfs = dir.path().join("rootfs");
    std::fs::create_dir_all(rootfs.join("etc")).unwrap();
    let outside = dir.path().join("outside.conf");
    std::fs::write(&outside, "nameserver 10.0.0.1\n").unwrap();
    std::os::unix::fs::symlink(&outside, rootfs.join("etc/resolv.conf")).unwrap();
    prepare(&rootfs, (0, 0), false).unwrap();
    let read = |name: &str| std::fs::read_to_string(rootfs.join("etc").join(name)).unwrap();
    assert_eq!(read("resolv.conf"), format!("nameserver {DNS}\n"));
    assert!(read("hosts").contains("localhost") && read("hostname") == "weft\n");
    assert_eq!(
        std::fs::read_to_string(&outside).unwrap(),
        "nameserver 10.0.0.1\n",
        "the link was not followed"
    );
    assert!(!rootfs.join("etc/resolv.conf").symlink_metadata().unwrap().file_type().is_symlink());
}

#[test]
fn hands_every_file_of_the_image_to_the_apps_user_where_the_agent_is_root() {
    let dir = weft_testkit::TempDir::new("image-hand-over");
    let rootfs = dir.path().join("rootfs");
    std::fs::create_dir_all(rootfs.join("app/node_modules")).unwrap();
    std::fs::write(rootfs.join("app/server.js"), "// the app").unwrap();
    std::os::unix::fs::symlink("/nowhere", rootfs.join("app/dangling")).unwrap();
    let user = crate::config::NOBODY;
    prepare(&rootfs, user, true).unwrap();
    for path in ["", "app", "app/node_modules", "app/server.js", "app/dangling", "etc/hosts"] {
        let meta = rootfs.join(path).symlink_metadata().unwrap();
        assert_eq!((meta.uid(), meta.gid()), user, "{path}");
    }
}

/// The app's user, root of nothing outside its namespace, passes through every folder above its filesystem to start
/// from it: one closed to it is named, where runc would say only "remount-private ... permission denied".
#[test]
fn says_which_folder_above_the_image_is_closed_to_the_apps_user() {
    use std::os::unix::fs::PermissionsExt;
    let dir = weft_testkit::TempDir::new("image-reach");
    let closed = dir.path().join(".weft-image");
    let rootfs = closed.join("rootfs");
    std::fs::create_dir_all(&rootfs).unwrap();
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o700)).unwrap();
    let why = prepare(&rootfs, crate::config::NOBODY, true).unwrap_err().to_string();
    assert!(why.contains(&format!("{} is closed to the app's user", closed.display())), "{why}");
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o711)).unwrap();
    prepare(&rootfs, crate::config::NOBODY, true).unwrap();
}

#[test]
fn finds_a_socket_listening_on_a_port_in_procs_table() {
    let header =
        "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode";
    let open =
        "   0: 00000000:0BB8 00000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 1 1";
    let connected =
        "   1: 0100007F:0BB8 0100007F:A1B2 01 00000000:00000000 00:00000000 00000000     0        0 2 1";
    let six = "   0: 00000000000000000000000000000000:0050 00000000000000000000000000000000:0000 0A 0 0 0 0 0 0 3 1";
    assert!(listens_on(open, 3000));
    assert!(!listens_on(open, 3001));
    assert!(!listens_on(connected, 3000), "a connection on the port is not a listener");
    assert!(listens_on(six, 80));
    assert!(!listens_on(header, 3000));
    assert_eq!(listening(u32::MAX, 3000), None, "no such process: cannot say");
}

/// An image's filesystem in `rootfs` holding `program` at `/bin/<name>` and every library it loads, as `ldd` says:
/// a real image, with nothing of the server's beside it.
pub(crate) fn image_of(program: &str, rootfs: &Path) -> String {
    let copy = |from: &Path, to: &Path| {
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(from, to).unwrap();
    };
    let ldd =
        String::from_utf8(std::process::Command::new("ldd").arg(program).output().unwrap().stdout).unwrap();
    for library in ldd.split_whitespace().filter(|word| word.starts_with('/')) {
        copy(Path::new(library), &rootfs.join(library.trim_start_matches('/')));
    }
    let name = Path::new(program).file_name().unwrap().to_str().unwrap();
    copy(Path::new(program), &rootfs.join("bin").join(name));
    format!("/bin/{name}")
}

/// A port of Weft's range no one listens on now.
fn free_port() -> u16 {
    use std::hash::BuildHasher;
    let random = std::collections::hash_map::RandomState::new();
    (0..100)
        .map(|n| 20_000 + u16::try_from(random.hash_one(n) % 10_000).unwrap())
        .find(|port| std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, *port)).is_ok())
        .unwrap()
}

#[test]
fn runs_an_image_in_a_network_of_its_own_reached_on_the_servers_loopback() {
    use std::io::Write;

    let fixture = crate::runtime::tests::fixture();
    let runtime = fixture.runtime();
    let build = crate::runtime::tests::build(&fixture, "rev_1");
    let rootfs = build.join(".weft-image/rootfs");
    let nc = image_of("/usr/bin/nc", &rootfs);
    let config = ImageConfig {
        entrypoint: vec![nc],
        cmd: vec!["-lk".to_owned(), "3000".to_owned()],
        exposed_ports: vec![3000],
        ..ImageConfig::default()
    };
    let port = free_port();
    let id = "prj_1.rev_1.web";
    let spec = ProcessSpec {
        image: Some(ImageProcess { rootfs: rootfs.clone(), config, port }),
        ..crate::runtime::tests::spec(id, "", &build)
    };
    runtime.start(&spec).unwrap();
    crate::runtime::tests::eventually(|| runtime.listening(id) == Some(true));
    assert_eq!(runtime.listening("prj_1.rev_1.other"), None, "only an image app's network is its own");
    let mut visitor = std::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).unwrap();
    visitor.write_all(b"hello from the router\n").unwrap();
    crate::runtime::tests::eventually(|| runtime.read_output(id, 0).0.contains("hello from the router"));
    let meta = rootfs.join("bin/nc").symlink_metadata().unwrap();
    assert_eq!(
        (meta.uid(), meta.gid()),
        crate::config::NOBODY,
        "the image is handed to the user the app runs as"
    );
    let refused = runtime.checkpoint(id, &fixture.dir.path().join("snapshot")).unwrap_err().to_string();
    assert!(refused.contains("not snapshotted"), "{refused}");
    let pasta = std::fs::read_to_string(runtime.bundle(id).join("pasta.pid")).unwrap();
    let pasta = pasta.trim().to_owned();
    let user = |pid: &str| {
        let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
        status
            .lines()
            .find_map(|l| l.strip_prefix("Uid:"))
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .to_owned()
    };
    assert_eq!(user(&pasta), crate::config::NOBODY.0.to_string(), "pasta runs as the app's user, not root");
    let holder = std::fs::read_to_string(runtime.bundle(id).join("holder.pid")).unwrap();
    let holder = holder.trim().to_owned();
    assert_eq!(user(&holder), crate::config::NOBODY.0.to_string(), "its namespaces are the app's user's");
    let uid_map = std::fs::read_to_string(format!("/proc/{holder}/uid_map")).unwrap();
    assert_eq!(
        uid_map.split_whitespace().collect::<Vec<_>>(),
        ["0", &crate::config::NOBODY.0.to_string(), "1"],
        "root inside is the app's user and no one else"
    );
    runtime.stop(id).unwrap();
    crate::runtime::tests::eventually(|| runtime.listening(id).is_none());
    let runs = |pid: &str| {
        std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .is_ok_and(|stat| crate::network::parsed(&stat).is_some_and(|(_, state, _)| state != 'Z'))
    };
    assert!(!runs(&pasta), "pasta ends with the app");
    assert!(!runs(&holder), "and so does what held its namespaces");
    assert!(
        std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).is_ok(),
        "its port is free again"
    );
}
