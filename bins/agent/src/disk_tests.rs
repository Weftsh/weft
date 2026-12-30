use std::io::{Error, ErrorKind};
use std::time::{Duration, SystemTime};

use rustix::io::Errno;
use weft_contracts::{HostRoute, RouteEnvironment, RoutingTable};
use weft_domain::{ConfigKind, DeploySpec, DiskWrites, ImageConfig};
use weft_testkit::TempDir;

use super::{DiskWatch, graver, is_the_apps_doing, measure, walk};

/// Writes `path` under `root`, changed at `at`.
fn file(root: &std::path::Path, path: &str, bytes: usize, at: SystemTime) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, vec![b'x'; bytes]).unwrap();
    std::fs::File::options().write(true).open(&path).unwrap().set_modified(at).unwrap();
}

/// A build of `prj_1`/`rev` kept in `data` an hour ago (`image`: from a Dockerfile), its own files older still.
fn built(data: &TempDir, rev: &str, image: bool) -> std::path::PathBuf {
    let builds = data.path().join("builds/prj_1");
    let folder = builds.join(rev);
    let root = if image { folder.join(ImageConfig::ROOTFS) } else { folder };
    let long_ago = SystemTime::now() - Duration::from_secs(7_200);
    for path in ["server.py", "static/app.css", "etc/hostname"] {
        file(&root, path, 10, long_ago);
    }
    let mut spec = DeploySpec::empty(ConfigKind::Procfile);
    spec.image = image.then(ImageConfig::default);
    let kept = builds.join(format!("{rev}.deploy.json"));
    std::fs::write(&kept, serde_json::to_vec(&spec).unwrap()).unwrap();
    let hour_ago = SystemTime::now() - Duration::from_secs(3_600);
    std::fs::File::options().write(true).open(&kept).unwrap().set_modified(hour_ago).unwrap();
    root
}

fn routes(revisions: &[&str]) -> RoutingTable {
    let routes = revisions.iter().map(|rev| HostRoute {
        host: format!("{rev}.weft.test"),
        project: "prj_1".to_owned(),
        revision: (*rev).to_owned(),
        environment: RouteEnvironment::Production,
        freeze_after_seconds: None,
        moving: None,
        spread_from: None,
        memory_mb: None,
        runs_as_production: false,
        servers: Vec::new(),
        published: Vec::new(),
    });
    RoutingTable { routes: routes.collect(), ..RoutingTable::default() }
}

#[test]
fn counts_the_files_an_app_changed_since_its_build_was_kept_and_not_the_caches_it_fills() {
    let data = TempDir::new("disk-app");
    let root = built(&data, "rev_1", false);
    let now = SystemTime::now();
    file(&root, "data/notes.txt", 30, now);
    file(&root, "data/uploads/a.png", 1_000, now);
    file(&root, "server.py", 12, now);
    for cache in ["node_modules/left/index.js", ".next/cache/fetch", "lib/__pycache__/x.pyc"] {
        file(&root, cache, 5_000, now);
    }
    let writes = measure(&data.path().join("builds/prj_1"), "rev_1").unwrap();
    assert_eq!((writes.files, writes.bytes), (3, 1_042));
    assert_eq!(writes.places, ["data/", "data/uploads/", "server.py"]);
}

#[test]
fn measures_an_image_apps_own_root_and_not_the_folders_every_system_writes() {
    let data = TempDir::new("disk-image");
    let root = built(&data, "rev_1", true);
    let now = SystemTime::now();
    file(&root, "var/lib/postgresql/data/base", 8_192, now);
    for system in ["run/app.pid", "tmp/x", "var/log/app.log", "var/cache/apt/a", "var/run/b", "var/tmp/c"] {
        file(&root, system, 1, now);
    }
    file(&data.path().join("builds/prj_1/rev_1"), "outside-the-root.txt", 1, now);
    let writes = measure(&data.path().join("builds/prj_1"), "rev_1").unwrap();
    assert_eq!((writes.files, writes.places), (1, vec!["var/lib/".to_owned()]));
}

#[test]
fn measures_nothing_of_an_app_with_no_build_here_and_follows_no_link() {
    let data = TempDir::new("disk-links");
    assert_eq!(measure(&data.path().join("builds/prj_1"), "rev_9"), None);
    let root = built(&data, "rev_1", false);
    let elsewhere = TempDir::new("disk-elsewhere");
    file(elsewhere.path(), "secret/new.txt", 1, SystemTime::now());
    std::os::unix::fs::symlink(elsewhere.path(), root.join("linked")).unwrap();
    std::os::unix::fs::symlink(elsewhere.path().join("secret/new.txt"), root.join("file-link")).unwrap();
    assert_eq!(measure(&data.path().join("builds/prj_1"), "rev_1"), Some(DiskWrites::default()));
}

#[test]
fn stops_looking_at_its_most_entries() {
    let data = TempDir::new("disk-most");
    let now = SystemTime::now();
    for n in 0..10 {
        file(data.path(), &format!("f{n}"), 1, now);
    }
    let since = now - Duration::from_secs(60);
    let files = |most| {
        let mut files = 0;
        walk(&weft_folders::Folder::open(data.path()).unwrap(), since, most, |_| true, |_, _| files += 1)
            .unwrap();
        files
    };
    assert_eq!(files(4), 4);
    assert_eq!(files(100), 10);
}

#[test]
fn an_error_of_the_systems_leaves_an_app_out_and_none_the_app_can_bring_about() {
    let folders_own = || Error::other("it holds more folders than Weft goes through");
    for error in [Errno::NOENT.into(), Errno::ACCESS.into(), Errno::PERM.into(), folders_own()] {
        assert!(is_the_apps_doing(&error), "{error}");
    }
    for system in [Errno::IO, Errno::MFILE, Errno::NFILE, Errno::NOMEM, Errno::NOTDIR, Errno::STALE] {
        assert!(!is_the_apps_doing(&system.into()), "{system}");
        // Whichever came first, the app's own error does not hide it.
        for kept in [graver(system.into(), folders_own()), graver(folders_own(), system.into())] {
            assert_eq!(kept.raw_os_error(), Some(system.raw_os_error()));
        }
    }
    assert_eq!(graver(folders_own(), Errno::NOENT.into()).kind(), ErrorKind::NotFound);
}

#[test]
fn sends_a_change_once_all_of_it_every_five_minutes_and_walks_an_app_once_a_minute() {
    let data = TempDir::new("disk-watch");
    let root = built(&data, "rev_1", false);
    built(&data, "rev_2", false);
    let watch = DiskWatch::default();
    let table = routes(&["rev_1", "rev_2"]);
    let first = watch.to_send(data.path(), &table, 0);
    let sent: Vec<(&str, u64)> = first.apps.iter().map(|a| (a.revision.as_str(), a.writes.files)).collect();
    assert_eq!(sent, [("rev_1", 0), ("rev_2", 0)], "the first word on each, nothing written");
    watch.sent(&first, 0);
    assert!(watch.to_send(data.path(), &table, 1_000).apps.is_empty(), "nothing changed");
    file(&root, "uploads/a.png", 50, SystemTime::now());
    assert!(watch.to_send(data.path(), &table, 30_000).apps.is_empty(), "walked a minute ago at most");
    let changed = watch.to_send(data.path(), &table, 60_000);
    let sent: Vec<(&str, u64)> = changed.apps.iter().map(|a| (a.revision.as_str(), a.writes.files)).collect();
    assert_eq!(sent, [("rev_1", 1)]);
    watch.sent(&changed, 60_000);
    assert!(watch.to_send(data.path(), &table, 120_000).apps.is_empty());
    let again = watch.to_send(data.path(), &table, 300_000);
    let sent: Vec<&str> = again.apps.iter().map(|a| a.revision.as_str()).collect();
    assert_eq!(sent, ["rev_1"], "five minutes on, all with files in it, changed or not");
    watch.sent(&again, 300_000);
    assert!(watch.to_send(data.path(), &routes(&["rev_2"]), 400_000).apps.is_empty(), "rev_1 is not routed");
}
