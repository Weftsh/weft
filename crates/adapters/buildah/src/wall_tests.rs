//! The wall a build runs behind, tried from inside by a Dockerfile that means to get out.

use std::io::{Read, Write};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use weft_domain::build_cache::{CacheKind, ImageCache};
use weft_os::PrivateDir;
use weft_ports::ImageBuildError;
use weft_testkit::TempDir;

use super::super::run::Limit;
use super::super::testing::{Own, SHOP, With, script};
use super::{Behind, pasta};

/// A page only the server's own programs may read, on its loopback, as an app's port or the agent's is; and how often
/// it was asked for.
fn secret() -> (u16, Arc<AtomicUsize>) {
    let listener = weft_testkit::listener();
    let (port, asked) = (listener.local_addr().unwrap().port(), Arc::new(AtomicUsize::new(0)));
    let count = Arc::clone(&asked);
    std::thread::spawn(move || {
        for connection in listener.incoming() {
            count.fetch_add(1, Ordering::SeqCst);
            let mut connection = connection.unwrap();
            let _ = connection.read(&mut [0; 1024]);
            let _ = connection.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\ns3cr3t");
        }
    });
    (port, asked)
}

#[test]
fn lets_nothing_in_and_out_to_the_servers_loopback_only_its_proxies() {
    let args = pasta(false, true, &[3128, 8080]).join(" ");
    for part in ["--tcp-ports none", "--udp-ports none", "--udp-ns none", "--tcp-ns 3128,8080", "--no-map-gw"]
    {
        assert!(args.contains(part), "no {part}: {args}");
    }
    assert!(!args.contains("--runas"), "its own user already: {args}");
    let as_root = pasta(true, true, &[]).join(" ");
    assert!(as_root.contains("--tcp-ns none") && as_root.contains("--runas 0:0"), "{as_root}");
}

/// With the network a Dockerfile may ask for by name, which is the wall's here: neither the loopback of
/// the server nor its cloud's metadata service. The routes that refuse it are put up last, after the firewall that does
/// (`container_network::refusing`), so they stand for both.
#[test]
fn a_step_that_asks_for_the_hosts_network_reaches_neither_its_loopback_nor_its_metadata() {
    let own = Own::new("wall").with_base();
    let (port, asked) = secret();
    let step = format!(
        "FROM localhost/base\nRUN --network=host (exec 3<>/dev/tcp/127.0.0.1/{port}) 2>/dev/null && r=reached; \\\n\
         \x20 echo ${{r:-refused}} >/loopback; echo \"$(</proc/net/fib_trie)\" >/routes\n"
    );
    let built = own.build(&own.checkout("shop", &[("Dockerfile", &step)]));
    assert_eq!(built.file("loopback").trim(), "refused");
    assert_eq!(asked.load(Ordering::SeqCst), 0);
    let routes = built.file("routes");
    assert!(routes.contains("169.254.128.0") && routes.contains("PROHIBIT"), "{routes}");
}

/// buildah stopped at `mkdir /etc/containers/networks: read-only file system` for an agent run as root, on a server where
/// it had built nothing yet. As root, every build of these tests shows the same; CI's are not.
#[test]
fn root_finds_the_folder_buildah_would_make_in_the_servers_settings() {
    let etc = TempDir::new("wall-settings");
    Behind::settle(false, etc.path()).unwrap();
    assert_eq!(std::fs::read_dir(etc.path()).unwrap().count(), 0, "another user may write nothing there");
    for _ in ["the first build", "the next"] {
        Behind::settle(true, etc.path()).unwrap();
        assert!(etc.path().join("containers/networks").is_dir());
    }
}

/// buildah itself pulls a base image, not a step, as it fetches an `ADD` (the contract's case).
#[test]
fn no_base_image_is_pulled_from_the_servers_loopback() {
    let own = Own::new("wall-from");
    let (port, asked) = secret();
    let log = own.dir.path().join("log");
    let image = format!("127.0.0.1:{port}/a/b");
    own.buildah.pull(&own.store(SHOP), &image, &Limit::from_now(Duration::from_secs(60)), &log).unwrap();
    let said = std::fs::read_to_string(&log).unwrap();
    assert!(said.contains("connection refused"), "{said}");
    assert_eq!(asked.load(Ordering::SeqCst), 0);
}

/// An image can be named by the path of the store or the folder that holds it, whichever store the build is given: the
/// agent's data folder has to be out of sight.
#[test]
fn no_image_of_another_project_can_be_named_by_its_path() {
    let own = Own::new("wall-path");
    let other = ImageCache::Project("prj_other", CacheKind::Production);
    let theirs = own.checkout("other", &[("Dockerfile", "FROM scratch\nCOPY key /key\n"), ("key", "s3cr3t")]);
    own.build_as(&theirs, With { cache: other, ..With::default() }).config.unwrap();
    let store = own.store(other);
    let (root, run) = (store.dir().join("store"), store.dir().join("run"));
    let name =
        format!("containers-storage:[overlay@{}+{}]localhost/weft-prj_shop", root.display(), run.display());
    for dockerfile in [format!("FROM {name}\n"), format!("FROM scratch\nCOPY --from={name} /key /key\n")] {
        let built = own.build(&own.checkout("shop", &[("Dockerfile", &dockerfile)]));
        assert!(matches!(built.config, Err(ImageBuildError::Failed(_))), "{dockerfile}: {built:?}");
        assert!(!built.rootfs.join("key").exists());
    }
}

/// Where the wall cannot be raised whole nothing is run: here a folder the program is given is not there.
#[test]
fn starts_nothing_where_the_wall_does_not_stand() {
    let dir = TempDir::new("buildah-no-wall");
    let own = PrivateDir::in_folder(dir.path(), "own").unwrap();
    let mut wall = Behind {
        reads: Vec::new(),
        blank: Vec::new(),
        writes: vec![dir.path().to_owned()],
        own: &own,
        tmp: dir.path(),
        cwd: dir.path(),
        pasta: Path::new("pasta"),
    };
    let root = super::super::is_root();
    let (program, entry) = Behind::entry(root, Path::new("buildah"));
    let started = dir.path().join("started");
    let starts = |wall: &Behind<'_>| {
        let mut command = Command::new(program);
        let touch = (Path::new("touch"), &[started.clone().into()][..]);
        wall.raise(&mut command, (root, entry), touch, &dir.path().join("log")).unwrap();
        let out = command.output().unwrap();
        (
            out.status.success(),
            wall.stood(),
            started.exists(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    wall.reads.push(dir.path().join("missing"));
    let (succeeded, stood, ran, said) = starts(&wall);
    assert!(!succeeded && !stood && !ran, "{said}");
    wall.reads.clear();
    std::fs::remove_dir(own.join("root")).unwrap();
    let (succeeded, stood, ran, said) = starts(&wall);
    assert!(succeeded && stood && ran, "{said}");
}

/// The server's neighbours changed as pasta read them, twice (#2289): the build has its network all the same, and its
/// log names it once.
#[test]
fn a_build_has_its_network_though_the_servers_neighbours_change_as_it_is_made() {
    let mut own = Own::new("wall-again");
    let tries = own.programs().join("tries");
    let stand_in = format!(
        "echo >>'{0}'; [ \"$(wc -l <'{0}')\" -gt 2 ] || {{ echo 'netlink: Unexpected sequence number (0 != 15)' >&2; exit 1; }}\nexec pasta \"$@\"\n",
        tries.display()
    );
    own.buildah.pasta = script(&own.programs().join("pasta"), &stand_in);
    let built =
        own.build(&own.checkout("shop", &[("Dockerfile", "FROM scratch\nCOPY who /who\n"), ("who", "shop")]));
    assert!(built.config.is_ok(), "{built:?}");
    assert_eq!(built.file("who"), "shop");
    assert_eq!(built.log.matches("$ buildah build").count(), 1, "{}", built.log);
    // More where the neighbours of the machine this runs on changed too, as the third, a real pasta, read them.
    let tries = std::fs::read_to_string(&tries).unwrap().lines().count();
    assert!(tries >= 3, "{tries}");
}

/// Puts itself in the cgroup `$2`, with the server's cgroups the ones at `$1`, and becomes the rest.
const IN_A_CGROUP: &str = r#"set -eu; echo $$ >"$2/cgroup.procs"
[ "$1" = /sys/fs/cgroup ] || mount --bind "$1" /sys/fs/cgroup; shift 2; exec "$@""#;

/// By a cgroup, all that runs in it is stopped: an app, another project's build. Left out, loudly, where this machine
/// lets no test make one (GitHub's runners); a server's agent is always handed some.
#[test]
fn a_build_finds_no_cgroup_but_its_own() {
    let root = super::super::is_root();
    let all = ["/sys/fs/cgroup", "/sys/fs/cgroup/unified"].map(Path::new);
    let all = all.into_iter().find(|at| at.join("cgroup.controllers").exists());
    let own = std::fs::read_to_string("/proc/self/cgroup").unwrap();
    let own = own.lines().find_map(|line| line.strip_prefix("0::/")).unwrap_or_default();
    let build = all.map(|all| (all, all.join(own).join(format!("weft-wall-{}", std::process::id()))));
    let made = build.filter(|(_, build)| std::fs::create_dir_all(build.join("buildah")).is_ok());
    let Some((all, build)) = made else {
        eprintln!(
            "buildah wall_tests: no cgroup v2 a test may add to here; what a build finds of them not tried"
        );
        // GitHub's runners run the tests as a user that may make no cgroup, so CI leaves this out, and no other suite
        // tries it: it runs where the tests are root's and cgroup v2 is there, as on the factory's own machines.
        // ast-grep-ignore: test-passed-over-in-ci
        return;
    };
    let dir = TempDir::new("buildah-cgroup");
    let (own, log) = (PrivateDir::in_folder(dir.path(), "own").unwrap(), dir.path().join("log"));
    let writes = vec![dir.path().to_owned()];
    let (tmp, cwd) = (dir.path(), dir.path());
    let wall = Behind {
        reads: Vec::new(),
        blank: Vec::new(),
        writes,
        own: &own,
        tmp,
        cwd,
        pasta: Path::new("pasta"),
    };
    let mut command = Command::new(if root { "unshare" } else { "sh" });
    command.args(["--mount", "--", "sh"].into_iter().filter(|_| root)).args(["-c", IN_A_CGROUP, "sh"]);
    let (program, entry) = Behind::entry(root, Path::new("buildah"));
    command.args([all, &build.join("buildah"), program]);
    let look = "echo /sys/fs/cgroup/*/; while read -r line; do echo $line; done </proc/self/cgroup";
    wall.raise(&mut command, (root, entry), (Path::new("sh"), &["-c".into(), look.into()]), &log).unwrap();
    let out = command.output().unwrap();
    let _ = std::fs::remove_dir(build.join("buildah")).and_then(|()| std::fs::remove_dir(build));
    let said = std::fs::read_to_string(&log).unwrap_or_default();
    let lines: Vec<&str> = said.lines().collect();
    let found = (lines.first().copied(), lines.iter().rfind(|line| line.starts_with("0::")).copied());
    let stood = (Some("/sys/fs/cgroup/buildah/"), Some("0::/buildah"));
    assert_eq!(found, stood, "{said}{}", String::from_utf8_lossy(&out.stderr));
}
