//! The wall a build runs behind, tried from inside by a Dockerfile that means to get out.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use weft_domain::build_cache::{CacheKind, ImageCache};
use weft_os::PrivateDir;
use weft_ports::ImageBuildError;
use weft_testkit::TempDir;

use super::super::testing::{Own, SHOP, With};
use super::{Behind, pasta};

/// A page only the server's own programs may read, on its loopback, as an app's port or the agent's is; and how often
/// it was asked for.
fn secret() -> (u16, Arc<AtomicUsize>) {
    let listener = TcpListener::bind(("127.0.0.1", weft_testkit::free_port())).unwrap();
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

/// buildah itself pulls a base image, not a step, as it fetches an `ADD` (the contract's case).
#[test]
fn no_base_image_is_pulled_from_the_servers_loopback() {
    let own = Own::new("wall-from");
    let (port, asked) = secret();
    let log = own.dir.path().join("log");
    let image = format!("127.0.0.1:{port}/a/b");
    own.buildah.pull(&own.store(SHOP), &image, Duration::from_secs(60), &log).unwrap();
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

/// Where the wall cannot be raised whole nothing is run: here the data folder to hide is not there to be hidden.
#[test]
fn starts_nothing_where_the_wall_does_not_stand() {
    let dir = TempDir::new("buildah-no-wall");
    let own = PrivateDir::in_folder(dir.path(), "own").unwrap();
    let wall = Behind {
        data: &dir.path().join("missing"),
        seen: &[],
        own: &own,
        tmp: dir.path(),
        cwd: dir.path(),
        log: &dir.path().join("log"),
    };
    let root = super::super::is_root();
    let (program, entry) = Behind::entry(root, Path::new("buildah"));
    let mut command = Command::new(program);
    let started = dir.path().join("started");
    wall.raise(&mut command, (root, entry), Path::new("touch"), &[started.clone().into()]).unwrap();
    let out = command.output().unwrap();
    assert!(!out.status.success() && !wall.stood(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(!started.exists());
}
