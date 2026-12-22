use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use weft_adapter_crypto::sha256_hex;
use weft_domain::kept::{CacheArea, KeptObject};
use weft_domain::{BucketArea, ConfigKind, DeploySpec, ImageConfig, ObjectKey, ProjectId, RevisionId};
use weft_ports::{ObjectStore, StoreOperation};
use weft_testkit::{TempDir, block_on};

use super::{Caches, Watched, places, ship};
use crate::caches_files::{millis, read_exactly};
use crate::caches_keep::{Kept, Known, LARGEST, MOST_BYTES, Manifest, Sent, keep, put_back};
use crate::sealed::Taken;
use crate::sealed::tests::Sealing;

const AT: (&str, &str) = ("prj_1", "rev_1");

/// Writes `bytes` at `root/path`, changed at `at`.
fn file(root: &Path, path: &str, bytes: &[u8], at: SystemTime) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, bytes).unwrap();
    std::fs::File::options().write(true).open(&path).unwrap().set_modified(at).unwrap();
}

/// `prj_1`/`rev_1` built in `data` two hours ago and kept there an hour ago, with a page Next.js prerendered.
fn built(data: &TempDir, spec: &DeploySpec) -> PathBuf {
    let builds = data.path().join("builds/prj_1");
    let build = builds.join("rev_1");
    let long_ago = SystemTime::now() - Duration::from_secs(7_200);
    file(&build, "server.js", b"built", long_ago);
    file(&build, ".next/server/app/index.html", b"prerendered", long_ago);
    let kept = builds.join("rev_1.deploy.json");
    std::fs::write(&kept, serde_json::to_vec(spec).unwrap()).unwrap();
    let hour_ago = SystemTime::now() - Duration::from_secs(3_600);
    std::fs::File::options().write(true).open(&kept).unwrap().set_modified(hour_ago).unwrap();
    build
}

fn next_app() -> DeploySpec {
    DeploySpec::empty(ConfigKind::Procfile)
}

/// The caches of `prj_1`/`rev_1` in `data`, as a pass sees them.
fn here(data: &TempDir) -> Vec<super::Place> {
    super::built_here(data.path(), AT.0, AT.1)
}

fn keys(bucket: &Sealing) -> Vec<String> {
    let listed = block_on(ObjectStore::list(&*bucket.store, "")).unwrap();
    listed.iter().map(ToString::to_string).filter(|key| !key.ends_with("manifest.json")).collect()
}

fn list_of(area: CacheArea) -> KeptObject {
    let (project, revision) = (ProjectId::parse(AT.0).unwrap(), RevisionId::parse(AT.1).unwrap());
    KeptObject::AppCaches { area, project, revision }
}

fn manifest(bucket: &Sealing, area: CacheArea) -> Manifest {
    let Taken::Sealed(bytes) = bucket.take_bytes(&list_of(area)).unwrap() else { panic!("not sealed") };
    serde_json::from_slice(&bytes).unwrap()
}

/// What a manifest says of a file holding `bytes`.
fn holding(bytes: &[u8], modified: u64) -> Kept {
    Kept { size: bytes.len() as u64, sha256: sha256_hex(bytes), modified }
}

/// Puts what `bucket` keeps back into a new `data`, where the revision's build was just unpacked.
fn back_in(bucket: &Sealing, data: &TempDir) -> crate::caches_keep::PutBack {
    std::fs::create_dir_all(data.path().join("builds/prj_1/rev_1")).unwrap();
    put_back(bucket, AT, &places(data.path(), AT, Some(&next_app()), None)).unwrap()
}

#[test]
fn sends_what_the_app_cached_since_its_build_and_nothing_of_the_build() {
    let (data, bucket, mut known) = (TempDir::new("caches-send"), Sealing::default(), Known::default());
    let build = built(&data, &next_app());
    let now = SystemTime::now();
    file(&build, ".next/server/app/blog.html", b"rendered again", now);
    file(&build, ".next/cache/images/abc/60.17.e.webp", b"next's", now);
    file(&build, ".next/cache/fetch-cache/f00d", b"fetched", now);
    file(&build, ".next/cache/webpack/x.pack", b"not a cache that moves", now);
    file(&data.path().join("image-cache/prj_1/rev_1"), "k.webp", b"router's", now);
    file(&data.path().join("page-cache/prj_1/rev_1"), "0a1b", b"a kept page", now);
    let sent = keep(&bucket, AT, &here(&data), &mut known).unwrap();
    assert_eq!(sent, Sent { files: 5, removed: 0, over: false });
    assert_eq!(
        keys(&bucket),
        [
            "image-cache/prj_1/rev_1/next/abc/60.17.e.webp",
            "image-cache/prj_1/rev_1/router/k.webp",
            "isr/prj_1/rev_1/app/blog.html",
            "isr/prj_1/rev_1/fetch-cache/f00d",
            "isr/prj_1/rev_1/router/0a1b",
        ]
    );
    let kept = &manifest(&bucket, CacheArea::Pages).files["app/blog.html"];
    assert_eq!(*kept, holding(b"rendered again", millis(Some(now))));
}

#[test]
fn sends_a_file_again_only_once_it_changes_and_forgets_what_the_app_removed() {
    let (data, bucket, mut known) = (TempDir::new("caches-again"), Sealing::default(), Known::default());
    let build = built(&data, &next_app());
    file(&build, ".next/server/app/blog.html", b"one", SystemTime::now());
    keep(&bucket, AT, &here(&data), &mut known).unwrap();
    assert_eq!(keep(&bucket, AT, &here(&data), &mut known).unwrap(), Sent::default());
    // The page Next.js prerendered, rendered again, is the app's cache now.
    let later = SystemTime::now() + Duration::from_secs(5);
    file(&build, ".next/server/app/index.html", b"rendered again", later);
    file(&build, ".next/server/app/blog.html", b"two!", later);
    assert_eq!(keep(&bucket, AT, &here(&data), &mut known).unwrap().files, 2);
    std::fs::remove_file(build.join(".next/server/app/blog.html")).unwrap();
    assert_eq!(keep(&bucket, AT, &here(&data), &mut known).unwrap().removed, 1);
    assert_eq!(keys(&bucket), ["isr/prj_1/rev_1/app/index.html"]);
    assert_eq!(manifest(&bucket, CacheArea::Pages).files.keys().collect::<Vec<_>>(), ["app/index.html"]);
}

#[test]
fn never_sends_what_a_link_in_the_app_points_at() {
    let (data, bucket, mut known) = (TempDir::new("caches-links"), Sealing::default(), Known::default());
    let elsewhere = TempDir::new("caches-elsewhere");
    file(elsewhere.path(), "token", b"the server's secret", SystemTime::now());
    file(elsewhere.path(), "folder/page.html", b"the server's page", SystemTime::now());
    let build = built(&data, &next_app());
    let app = build.join(".next/server/app");
    std::os::unix::fs::symlink(elsewhere.path().join("token"), app.join("leak.html")).unwrap();
    std::os::unix::fs::symlink(elsewhere.path().join("folder"), app.join("blog")).unwrap();
    std::fs::create_dir_all(build.join(".next/cache")).unwrap();
    std::os::unix::fs::symlink(elsewhere.path(), build.join(".next/cache/fetch-cache")).unwrap();
    file(&app, "real.html", b"the app's own", SystemTime::now());
    keep(&bucket, AT, &here(&data), &mut known).unwrap();
    assert_eq!(keys(&bucket), ["isr/prj_1/rev_1/app/real.html"]);
    // A file read at a path through a link is refused, wherever the link is.
    assert_eq!(read_exactly(&build.join(".next/cache/fetch-cache/token"), LARGEST), None);
    assert_eq!(read_exactly(&app.join("real.html"), LARGEST).as_deref(), Some(&b"the app's own"[..]));
}

#[test]
fn passes_over_a_pipe_without_waiting_on_it_and_a_file_too_large_to_keep() {
    let data = TempDir::new("caches-pipe");
    let build = built(&data, &next_app());
    let pipe = build.join(".next/server/app/pipe.html");
    let made = std::process::Command::new("mkfifo").arg(&pipe).status().unwrap();
    assert!(made.success());
    assert_eq!(read_exactly(&pipe, LARGEST), None);
    let large = std::fs::File::create(build.join(".next/server/app/large.html")).unwrap();
    large.set_len(LARGEST + 1).unwrap();
    let (bucket, mut known) = (Sealing::default(), Known::default());
    assert_eq!(keep(&bucket, AT, &here(&data), &mut known).unwrap(), Sent::default());
}

#[test]
fn leaves_on_the_server_what_the_bucket_keeps_no_more_of() {
    let (data, bucket) = (TempDir::new("caches-full"), Sealing::default());
    let build = built(&data, &next_app());
    let old = Kept { size: MOST_BYTES - 3, ..holding(b"", 1) };
    let full = Manifest { files: [("app/old.html".to_owned(), old)].into() };
    bucket.keep_bytes(&list_of(CacheArea::Pages), serde_json::to_vec(&full).unwrap()).unwrap();
    // What the bucket keeps, as large as it says, and changed when it says: nothing to send of it.
    let old = std::fs::File::create(build.join(".next/server/app/old.html")).unwrap();
    old.set_len(MOST_BYTES - 3).unwrap();
    old.set_modified(UNIX_EPOCH + Duration::from_millis(1)).unwrap();
    file(&build, ".next/server/app/new.html", b"four", SystemTime::now());
    let sent = keep(&bucket, AT, &here(&data), &mut Known::default()).unwrap();
    assert!(sent.over && sent.files == 0, "{sent:?}");
}

#[test]
fn a_server_that_takes_the_build_puts_each_file_back_as_it_was() {
    let (first, bucket) = (TempDir::new("caches-first"), Sealing::default());
    let build = built(&first, &next_app());
    let rendered = UNIX_EPOCH + Duration::from_millis(1_800_000_000_123);
    file(&build, ".next/server/app/blog.html", b"rendered there", SystemTime::now());
    std::fs::File::options()
        .write(true)
        .open(build.join(".next/server/app/blog.html"))
        .unwrap()
        .set_modified(rendered)
        .unwrap();
    file(&first.path().join("image-cache/prj_1/rev_1"), "k.webp", b"router's", SystemTime::now());
    file(&first.path().join("page-cache/prj_1/rev_1"), "0a1b", b"a kept page", SystemTime::now());
    keep(&bucket, AT, &here(&first), &mut Known::default()).unwrap();
    let next = TempDir::new("caches-next");
    std::fs::create_dir_all(next.path().join("builds/prj_1/rev_1")).unwrap();
    let back = put_back(&bucket, AT, &places(next.path(), AT, Some(&next_app()), None)).unwrap();
    assert_eq!((back.files, back.failed), (3, 0));
    assert_eq!(std::fs::read(next.path().join("page-cache/prj_1/rev_1/0a1b")).unwrap(), b"a kept page");
    let page = next.path().join("builds/prj_1/rev_1/.next/server/app/blog.html");
    assert_eq!(std::fs::read(&page).unwrap(), b"rendered there");
    assert_eq!(std::fs::metadata(&page).unwrap().modified().unwrap(), rendered);
    assert_eq!(std::fs::read(next.path().join("image-cache/prj_1/rev_1/k.webp")).unwrap(), b"router's");
    // What it put back is what the bucket keeps: its first pass sends none of it again.
    let mut known = Known::default();
    let kept = next.path().join("builds/prj_1/rev_1.deploy.json");
    std::fs::write(kept, serde_json::to_vec(&next_app()).unwrap()).unwrap();
    assert_eq!(keep(&bucket, AT, &here(&next), &mut known).unwrap(), Sent::default());
}

#[test]
fn a_server_that_took_the_caches_removes_from_the_bucket_what_its_app_then_removes() {
    let (first, bucket) = (TempDir::new("caches-gave"), Sealing::default());
    let build = built(&first, &next_app());
    file(&build, ".next/cache/images/a/60.1.old.webp", b"old", SystemTime::now());
    keep(&bucket, AT, &here(&first), &mut Known::default()).unwrap();
    let next = TempDir::new("caches-took");
    let into = next.path().join("builds/prj_1/rev_1");
    std::fs::create_dir_all(&into).unwrap();
    let back = put_back(&bucket, AT, &places(next.path(), AT, Some(&next_app()), None)).unwrap();
    assert_eq!(back.names.iter().collect::<Vec<_>>(), ["next/a/60.1.old.webp"]);
    std::fs::write(
        next.path().join("builds/prj_1/rev_1.deploy.json"),
        serde_json::to_vec(&next_app()).unwrap(),
    )
    .unwrap();
    // Next.js optimises the image again, removing the one it had, before the server's first pass looks.
    std::fs::remove_file(into.join(".next/cache/images/a/60.1.old.webp")).unwrap();
    file(&into, ".next/cache/images/a/60.2.new.webp", b"new", SystemTime::now() + Duration::from_secs(1));
    let mut known = Known::default();
    known.took(back.names);
    keep(&bucket, AT, &here(&next), &mut known).unwrap();
    assert_eq!(keys(&bucket), ["image-cache/prj_1/rev_1/next/a/60.2.new.webp"]);
}

#[test]
fn puts_nothing_back_through_a_link_in_the_build_or_outside_its_places() {
    let (first, bucket) = (TempDir::new("caches-from"), Sealing::default());
    let build = built(&first, &next_app());
    file(&build, ".next/server/app/blog.html", b"page", SystemTime::now());
    keep(&bucket, AT, &here(&first), &mut Known::default()).unwrap();
    let mut forged = manifest(&bucket, CacheArea::Pages);
    for name in ["app/../../escaped.html", "elsewhere/x.html", "app/.hidden"] {
        forged.files.insert(name.to_owned(), holding(b"page", 1));
    }
    bucket.keep_bytes(&list_of(CacheArea::Pages), serde_json::to_vec(&forged).unwrap()).unwrap();
    // The next build's `.next` is a link out of it: nothing is written through it.
    let (next, elsewhere) = (TempDir::new("caches-to"), TempDir::new("caches-target"));
    let into = next.path().join("builds/prj_1/rev_1");
    std::fs::create_dir_all(&into).unwrap();
    std::os::unix::fs::symlink(elsewhere.path(), into.join(".next")).unwrap();
    let back = put_back(&bucket, AT, &places(next.path(), AT, Some(&next_app()), None)).unwrap();
    assert_eq!((back.files, back.failed), (0, 1), "{back:?}");
    assert_eq!(std::fs::read_dir(elsewhere.path()).unwrap().count(), 0);
    assert!(!next.path().join("builds/escaped.html").exists());
}

#[test]
fn refuses_a_file_that_is_not_the_size_its_manifest_says() {
    let (first, bucket) = (TempDir::new("caches-size"), Sealing::default());
    let build = built(&first, &next_app());
    file(&build, ".next/server/app/blog.html", b"page", SystemTime::now());
    keep(&bucket, AT, &here(&first), &mut Known::default()).unwrap();
    let key = ObjectKey::new(BucketArea::Isr, "prj_1/rev_1/app/blog.html").unwrap();
    block_on(ObjectStore::put(&*bucket.store, &key, b"another page".to_vec())).unwrap();
    let next = TempDir::new("caches-size-next");
    std::fs::create_dir_all(next.path().join("builds/prj_1/rev_1")).unwrap();
    let back = put_back(&bucket, AT, &places(next.path(), AT, Some(&next_app()), None)).unwrap();
    assert_eq!((back.files, back.failed), (0, 1));
    assert!(!next.path().join("builds/prj_1/rev_1/.next/server/app/blog.html").exists());
}

#[test]
fn two_servers_running_one_revision_keep_what_each_other_sent() {
    let bucket = Sealing::default();
    let (one, two) = (TempDir::new("caches-one"), TempDir::new("caches-two"));
    file(&built(&one, &next_app()), ".next/server/app/a.html", b"a", SystemTime::now());
    file(&built(&two, &next_app()), ".next/server/app/b.html", b"b", SystemTime::now());
    let (mut first, mut second) = (Known::default(), Known::default());
    keep(&bucket, AT, &here(&one), &mut first).unwrap();
    keep(&bucket, AT, &here(&two), &mut second).unwrap();
    let names: Vec<String> = manifest(&bucket, CacheArea::Pages).files.into_keys().collect();
    assert_eq!(names, ["app/a.html", "app/b.html"]);
}

#[test]
fn a_bucket_that_refuses_is_tried_again_and_its_log_told_once() {
    let (data, bucket, mut watched) =
        (TempDir::new("caches-refused"), Sealing::default(), Watched::default());
    file(&built(&data, &next_app()), ".next/server/app/a.html", b"a", SystemTime::now());
    bucket.store.deny(StoreOperation::Put);
    let failed = keep(&bucket, AT, &here(&data), &mut watched.known);
    assert_eq!(watched.say(failed).len(), 1);
    let again = keep(&bucket, AT, &here(&data), &mut watched.known);
    assert!(watched.say(again).is_empty());
    bucket.store.allow(StoreOperation::Put);
    let sent = keep(&bucket, AT, &here(&data), &mut watched.known);
    let said = watched.say(sent);
    assert_eq!(
        said,
        ["keeps its cached images and pages in the team's bucket, for any server that takes it"]
    );
    let quiet = keep(&bucket, AT, &here(&data), &mut watched.known);
    assert!(watched.say(quiet).is_empty());
}

/// Kept before it could be sealed, its build is for another server to start from: whether its caches reached the bucket
/// says nothing of that.
#[test]
fn a_build_waits_to_be_sealed_whatever_became_of_its_caches() {
    let (data, bucket) = (TempDir::new("caches-anew"), Sealing::default());
    built(&data, &next_app());
    file(&data.path().join("page-cache/prj_1/rev_1"), "0a1b", b"a kept page", SystemTime::now());
    bucket.store.deny(StoreOperation::Put);
    let mut anew = false;
    let said = ship(&bucket, data.path(), AT, &mut Watched::default(), &mut anew);
    assert!(said[0].starts_with("could not keep its caches"), "{said:?}");
    assert!(anew && crate::keeping::waits(data.path(), AT.0, AT.1));
}

#[test]
fn a_pass_starts_once_a_minute_and_never_beside_another() {
    let caches = Caches::default();
    let running = caches.start(0).unwrap();
    assert!(caches.start(60_000).is_none(), "one is running");
    drop(running);
    assert!(caches.start(59_999).is_none(), "a minute has not gone by");
    assert!(caches.start(60_000).is_some());
}

#[test]
fn next_js_caches_are_at_its_root_directory_and_an_image_app_has_only_the_routers() {
    let data = TempDir::new("caches-places");
    let mut spec = next_app();
    spec.build.root_directory = Some("apps/web".to_owned());
    let found = places(data.path(), AT, Some(&spec), None);
    let unders: Vec<&str> = found.iter().map(|place| place.under.as_str()).collect();
    assert_eq!(
        unders,
        [
            "image-cache/prj_1/rev_1",
            "page-cache/prj_1/rev_1",
            "apps/web/.next/cache/images",
            "apps/web/.next/cache/fetch-cache",
            "apps/web/.next/server/app",
            "apps/web/.next/server/pages",
        ]
    );
    spec.image = Some(ImageConfig::default());
    assert_eq!(places(data.path(), AT, Some(&spec), None).len(), 2);
}

#[path = "caches_planted_tests.rs"]
mod planted;

/// An app's caches come back several files at a time, into folders none of which is there yet: two that both found one
/// missing both made it, and the later of them counted its file as one that could not be put back.
#[test]
fn files_put_back_at_once_share_the_folders_they_make() {
    let data = TempDir::new("caches-at-once");
    for round in 0..200 {
        let start = std::sync::Barrier::new(4);
        std::thread::scope(|scope| {
            for file in ["a.html", "a.rsc", "a.meta", "a.body"] {
                let (start, at, base) = (&start, format!("{round}/server/app/{file}"), data.path());
                scope.spawn(move || {
                    start.wait();
                    crate::caches_files::write_within(base, &at, b"x", 1).unwrap();
                });
            }
        });
    }
}
