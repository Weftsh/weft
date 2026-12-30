use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use weft_contracts::{ServiceCheck, ServiceLimits};
use weft_domain::{DiskFloor, FreeDisk};
use weft_testkit::TempDir;

use super::*;

const POSTGRES: &str =
    "postgres:16-alpine@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const NEWER: &str =
    "postgres:16-alpine@sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const REFUSED: &str = "manifest unknown: no such digest";

/// Builds a filesystem that holds the Dockerfile it was made from, as `built`, and a link `run` out of the image.
#[derive(Default)]
struct Images {
    built: Mutex<Vec<String>>,
    failing: Mutex<bool>,
    outside: PathBuf,
}

impl Images {
    fn count(&self) -> usize {
        self.built.lock().unwrap().len()
    }

    fn fail(&self, failing: bool) {
        *self.failing.lock().unwrap() = failing;
    }
}

impl ImageBuilder for Images {
    fn build(&self, build: &ImageBuild<'_>) -> Result<ImageConfig, ImageBuildError> {
        let dockerfile = std::fs::read_to_string(build.context.join(build.dockerfile)).unwrap();
        self.built.lock().unwrap().push(dockerfile.clone());
        if *self.failing.lock().unwrap() {
            return Err(ImageBuildError::Failed(REFUSED.to_owned()));
        }
        weft_folders::remove(build.rootfs).unwrap();
        std::fs::create_dir_all(build.rootfs.join("etc")).unwrap();
        std::fs::write(build.rootfs.join("built"), &dockerfile).unwrap();
        symlink(&self.outside, build.rootfs.join("run")).unwrap();
        symlink(self.outside.join("passwd"), build.rootfs.join("etc/passwd")).unwrap();
        Ok(ImageConfig { cmd: vec![dockerfile], ..ImageConfig::default() })
    }
}

/// A server with one service on it, whose disk has `free` percent of its space free.
struct Server {
    data: TempDir,
    images: Images,
    free: Arc<Mutex<u64>>,
    floor: FloorWatch,
    image: ServiceImage,
    start: Instant,
}

impl Server {
    fn new() -> Self {
        let data = TempDir::new("service-image");
        let outside = data.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("passwd"), "the server's").unwrap();
        let free = Arc::new(Mutex::new(50));
        let read = Arc::clone(&free);
        let gauge = move |_: &Path| {
            let bytes_free = *read.lock().unwrap();
            Some(FreeDisk { bytes_free, bytes_total: 100, files_free: 50, files_total: 100 })
        };
        let floor = FloorWatch::new(data.path().to_owned(), DiskFloor::DEFAULT, Arc::new(gauge));
        let image = restarted(&data);
        let images = Images { outside, ..Images::default() };
        Self { data, images, free, floor, image, start: Instant::now() }
    }

    fn folder(&self) -> &ServiceFolder {
        &self.image.folder
    }

    /// Asks for `service`'s image `seconds` after the start.
    fn had(&mut self, service: &AgentService, seconds: u64) -> Result<ImageConfig, String> {
        let now = self.start + Duration::from_secs(seconds);
        self.image.had(service, Some(&self.images), &self.floor, now)
    }

    fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.folder().path().join(path)).unwrap()
    }

    fn names(&self) -> Vec<String> {
        let entries = std::fs::read_dir(self.folder().path()).unwrap();
        let mut names: Vec<String> =
            entries.map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }
}

/// What a new agent knows of the service.
fn restarted(data: &TempDir) -> ServiceImage {
    ServiceImage::of(ServiceFolder::of(data.path(), "svc_1").unwrap())
}

fn service(image: &str, files: &[(&str, &str)]) -> AgentService {
    AgentService {
        id: "svc_1".to_owned(),
        name: "shop-db".to_owned(),
        image: image.to_owned(),
        command: Vec::new(),
        variables: BTreeMap::new(),
        files: files.iter().map(|(path, holds)| ((*path).to_owned(), (*holds).to_owned())).collect(),
        data: "/var/lib/postgresql/data".to_owned(),
        port: 5432,
        check: ServiceCheck::Tcp { port: 5432 },
        limits: ServiceLimits { memory_mb: 512, cpu_millis: 1000, pids: 256 },
        work: None,
        cannot_start: None,
    }
}

#[test]
fn fetches_an_image_by_its_digest_once_and_a_new_agent_reads_how_it_runs() {
    let mut server = Server::new();
    let postgres = service(POSTGRES, &[("/etc/weft/start.sh", "exec postgres")]);
    let runs = server.had(&postgres, 0).unwrap();
    assert_eq!(*server.images.built.lock().unwrap(), [format!("FROM {POSTGRES}\n")]);
    assert_eq!(server.read("rootfs/built"), format!("FROM {POSTGRES}\n"));
    assert_eq!(server.read("rootfs/etc/weft/start.sh"), "exec postgres");
    assert_eq!(server.names(), ["data", "dumps", "image.json", "rootfs"], "nothing else is left");

    server.image = restarted(&server.data);
    *server.free.lock().unwrap() = 0;
    assert_eq!(server.had(&postgres, 1), Ok(runs), "also on a full disk, which it adds nothing to");
    assert_eq!(server.images.count(), 1);
}

#[test]
fn another_image_gets_a_new_filesystem_and_the_data_stays() {
    let mut server = Server::new();
    server.had(&service(POSTGRES, &[("/etc/old", "")]), 0).unwrap();
    std::fs::write(server.folder().data().join("PG_VERSION"), "16").unwrap();

    server.images.fail(true);
    server.had(&service(NEWER, &[]), 1).unwrap_err();
    assert_eq!(server.read("rootfs/built"), format!("FROM {POSTGRES}\n"), "until the new one is whole");
    server.had(&service(POSTGRES, &[]), 2).unwrap();

    server.images.fail(false);
    server.had(&service(NEWER, &[]), 61).unwrap();
    assert_eq!(server.read("rootfs/built"), format!("FROM {NEWER}\n"));
    assert!(!server.folder().rootfs().join("etc/old").exists());
    assert_eq!(server.read("data/PG_VERSION"), "16");
}

/// The agent stopped with half a filesystem fetched, or between the steps that put a whole one in its place.
#[test]
fn an_agent_stopped_halfway_begins_again() {
    for left in ["rootfs.next", "rootfs"] {
        let mut server = Server::new();
        let half = server.folder().path().join(left);
        std::fs::create_dir_all(&half).unwrap();
        std::fs::write(half.join("half"), "").unwrap();
        server.had(&service(POSTGRES, &[]), 0).unwrap();
        assert_eq!(server.images.count(), 1, "{left}");
        assert!(!server.folder().rootfs().join("half").exists(), "{left}");
        assert_eq!(server.names(), ["data", "dumps", "image.json", "rootfs"], "{left}");
    }
}

#[test]
fn writes_no_file_through_a_link_in_the_image() {
    let mut server = Server::new();
    let outside = server.images.outside.clone();
    server.had(&service(POSTGRES, &[("/etc/passwd", "the service's")]), 0).unwrap();
    assert_eq!(server.read("rootfs/etc/passwd"), "the service's", "a link in its place is replaced");
    assert_eq!(std::fs::read_to_string(outside.join("passwd")).unwrap(), "the server's");

    for path in ["/run/weft.conf", "/../../weft.conf"] {
        let said = server.had(&service(NEWER, &[(path, "")]), 0).unwrap_err();
        assert!(said.starts_with(&format!("cannot write {path} into the image's filesystem: ")), "{said}");
        assert_eq!(server.names(), ["context", "data", "dumps", "image.json", "rootfs"]);
        server.image = restarted(&server.data);
    }
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 1);
    assert_eq!(server.read("rootfs/built"), format!("FROM {POSTGRES}\n"));
}

#[test]
fn tries_an_image_that_cannot_be_fetched_once_a_minute_and_ten_times() {
    let mut server = Server::new();
    server.images.fail(true);
    let postgres = service(POSTGRES, &[]);
    let said = Err(format!("cannot fetch {POSTGRES}: {REFUSED}"));
    for second in 0..1_200 {
        assert_eq!(server.had(&postgres, second), said, "at {second}");
        let tries = usize::try_from(second / 60 + 1).unwrap().min(10);
        assert_eq!(server.images.count(), tries, "at {second}");
    }
    // Another image has tries of its own, and the first one has none left after it.
    server.had(&service(NEWER, &[]), 1_200).unwrap_err();
    assert_eq!(server.images.count(), 11);
    server.images.fail(false);
    assert_eq!(server.had(&postgres, 9_000), said);
    assert_eq!(server.images.count(), 11);

    server.image = restarted(&server.data);
    server.had(&postgres, 9_001).unwrap();
}

#[test]
fn an_image_that_was_fetched_after_all_has_all_its_tries_again() {
    let mut server = Server::new();
    server.images.fail(true);
    server.had(&service(POSTGRES, &[]), 0).unwrap_err();
    server.images.fail(false);
    server.had(&service(POSTGRES, &[]), 60).unwrap();
    assert!(server.image.failed.is_empty());
}

#[test]
fn fetches_nothing_under_the_floor_of_free_disk_and_counts_no_try() {
    let mut server = Server::new();
    *server.free.lock().unwrap() = 1;
    let postgres = service(POSTGRES, &[]);
    for second in 0..20 {
        let said = server.had(&postgres, second).unwrap_err();
        assert!(said.starts_with("this server's disk is nearly full: 1% of its space is free"), "{said}");
    }
    assert_eq!(server.images.count(), 0);
    *server.free.lock().unwrap() = 50;
    server.had(&postgres, 20).unwrap();
}

#[test]
fn fetches_nothing_that_is_not_named_by_a_digest_alone() {
    let digest = "a".repeat(64);
    let named = [
        "postgres:16-alpine".to_owned(),
        "postgres@sha256:aaaa".to_owned(),
        format!("@sha256:{digest}"),
        format!("postgres@sha256:{digest}\nRUN id"),
        format!("postgres\nRUN id #@sha256:{digest}"),
        format!("--platform=linux/arm64 postgres@sha256:{digest}"),
        format!("$IMAGE@sha256:{digest}"),
    ];
    for image in named {
        let mut server = Server::new();
        assert!(server.had(&service(&image, &[]), 0).is_err(), "{image:?}");
        assert_eq!(server.images.count(), 0, "{image:?}");
    }
}

#[test]
fn says_that_a_server_without_an_image_builder_cannot_fetch_one() {
    let mut server = Server::new();
    let said = server.image.had(&service(POSTGRES, &[]), None, &server.floor, server.start).unwrap_err();
    assert_eq!(said, "a service's image is fetched with buildah, which this server lacks");
}

#[test]
fn a_fetch_with_no_image_builder_is_a_try_that_failed() {
    let mut server = Server::new();
    let postgres = service(POSTGRES, &[]);
    for second in 0..1_200 {
        let now = server.start + Duration::from_secs(second);
        server.image.had(&postgres, None, &server.floor, now).unwrap_err();
        let tries = u32::try_from(second / 60 + 1).unwrap().min(10);
        assert_eq!(server.image.failed[POSTGRES].times, tries, "at {second}");
        assert!(!server.image.is_due(POSTGRES, now), "at {second}");
    }
}
