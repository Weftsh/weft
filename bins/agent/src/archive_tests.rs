use std::os::unix::fs::{PermissionsExt, symlink};

use weft_contracts::seals::{Seal, TRAILER};
use weft_domain::kept::KeptObject;
use weft_domain::{ConfigKind, DeploySpec};
use weft_ports::ObjectStore;
use weft_testkit::{TempDir, block_on};

use super::*;
use crate::sealed::tests::Sealing;

fn built() -> Built {
    Built {
        commit: Some("0123abcd".to_owned()),
        note: Some(weft_domain::CommitNote::new("Fix the cart", "Ada Lovelace")),
        spec: DeploySpec::empty(ConfigKind::Detected),
    }
}

/// A checkout as a build leaves it: a page, an executable, a link between packages, a folder, and `.git`.
fn checkout(dir: &Path) {
    std::fs::create_dir_all(dir.join(".git/objects")).unwrap();
    std::fs::write(dir.join(".git/HEAD"), "ref: refs/heads/main").unwrap();
    std::fs::create_dir_all(dir.join("node_modules/.bin")).unwrap();
    std::fs::create_dir_all(dir.join("node_modules/.pnpm/left-pad@1/node_modules/left-pad")).unwrap();
    std::fs::write(dir.join("node_modules/.pnpm/left-pad@1/node_modules/left-pad/index.js"), "pad").unwrap();
    symlink(".pnpm/left-pad@1/node_modules/left-pad", dir.join("node_modules/left-pad")).unwrap();
    let tool = dir.join("node_modules/.bin/tool");
    std::fs::write(&tool, "#!/bin/sh\necho hi\n").unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(dir.join("index.html"), "<h1>v1</h1>").unwrap();
}

/// An archive of raw entries, named as given (`../x` included, which `tar::Builder` itself would refuse).
fn crafted(dir: &Path, entries: &[(&str, Option<&str>, &[u8])]) -> PathBuf {
    let path = dir.join("crafted.tar.gz");
    let gzip = GzEncoder::new(File::create(&path).unwrap(), Compression::fast());
    let mut tar = tar::Builder::new(gzip);
    for (name, link, body) in entries {
        let mut header = tar::Header::new_old();
        header.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
        header.set_mode(0o644);
        match link {
            Some(target) => {
                header.set_entry_type(tar::EntryType::Symlink);
                header.as_old_mut().linkname[..target.len()].copy_from_slice(target.as_bytes());
                header.set_size(0);
            }
            None => header.set_size(body.len() as u64),
        }
        header.set_cksum();
        tar.append(&header, *body).unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap();
    path
}

#[test]
fn a_build_comes_back_as_it_was_kept_without_its_git_folder() {
    let dir = TempDir::new("agent-archive");
    let (workdir, archive, other) =
        (dir.path().join("rev_1"), dir.path().join("rev_1.tar.gz"), dir.path().join("elsewhere/rev_1"));
    checkout(&workdir);
    pack(&workdir, &built(), &archive).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("stale.html"), "from before").unwrap();
    assert_eq!(unpack(&archive, &other).unwrap(), built());
    assert_eq!(std::fs::read_to_string(other.join("index.html")).unwrap(), "<h1>v1</h1>");
    assert!(!other.join(".git").exists(), "git's folder is not part of a build");
    assert!(!other.join("stale.html").exists(), "what was there before is replaced whole");
    let mode = std::fs::metadata(other.join("node_modules/.bin/tool")).unwrap().permissions().mode();
    assert_eq!(mode & 0o111, 0o111, "an executable stays executable");
    let link = other.join("node_modules/left-pad");
    assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    assert_eq!(std::fs::read_to_string(link.join("index.js")).unwrap(), "pad");
    assert!(!dir.path().join("elsewhere/.rev_1.unpacking").exists(), "nothing is left beside it");
}

#[test]
fn an_entry_that_climbs_out_is_never_written_outside() {
    let dir = TempDir::new("agent-archive");
    let workdir = dir.path().join("builds/proj_1/rev_1");
    let manifest = serde_json::to_vec(&built()).unwrap();
    let archive = crafted(
        dir.path(),
        &[
            ("weft.json", None, &manifest),
            ("../../../escaped.txt", None, b"owned"),
            ("build/../../../../also-escaped.txt", None, b"owned"),
            ("build/index.html", None, b"<h1>v1</h1>"),
        ],
    );
    let _ = unpack(&archive, &workdir);
    for escaped in ["escaped.txt", "also-escaped.txt", "builds/escaped.txt", "builds/proj_1/escaped.txt"] {
        assert!(!dir.path().join(escaped).exists(), "{escaped} was written");
    }
}

#[test]
fn a_build_that_is_a_link_is_refused_and_the_folder_left_as_it_was() {
    let dir = TempDir::new("agent-archive");
    let workdir = dir.path().join("rev_1");
    std::fs::create_dir_all(&workdir).unwrap();
    std::fs::write(workdir.join("index.html"), "kept").unwrap();
    let manifest = serde_json::to_vec(&built()).unwrap();
    let archive = crafted(dir.path(), &[("weft.json", None, &manifest), ("build", Some("/etc"), b"")]);
    let refused = unpack(&archive, &workdir).unwrap_err();
    assert!(refused.to_string().contains("is not a folder"), "{refused}");
    assert!(!std::fs::symlink_metadata(&workdir).unwrap().file_type().is_symlink());
    assert_eq!(std::fs::read_to_string(workdir.join("index.html")).unwrap(), "kept");
}

#[test]
fn an_archive_with_no_manifest_or_a_linked_one_is_not_a_build() {
    let dir = TempDir::new("agent-archive");
    let workdir = dir.path().join("rev_1");
    for entries in [
        vec![("build/index.html", None, b"x".as_slice())],
        vec![("weft.json", Some("/etc/hostname"), b"".as_slice()), ("build/index.html", None, b"x")],
    ] {
        let refused = unpack(&crafted(dir.path(), &entries), &workdir).unwrap_err();
        assert!(refused.to_string().contains("has no weft.json"), "{refused}");
        assert!(!workdir.exists());
    }
}

/// An agent of the release before looks for no seal, and unpacks what the bucket holds as it is there, its seal still at
/// the end: with these functions as they are, which are that release's own (v0.1.9), for a build and for a cache.
#[test]
fn a_sealed_archive_unpacks_with_its_seal_still_on_as_the_release_before_unpacks_it() {
    let (dir, bucket) = (TempDir::new("archive-sealed"), Sealing::default());
    let as_it_is_there = |object: &KeptObject| {
        let bytes = block_on(ObjectStore::get(&*bucket.store, &object.key())).unwrap().unwrap();
        let fetched = dir.path().join("fetched.tar.gz");
        std::fs::write(&fetched, &bytes).unwrap();
        assert!(Seal::read(&bytes[bytes.len() - TRAILER..]).is_some(), "its seal is still on");
        fetched
    };
    let (workdir, packed) = (dir.path().join("rev_1"), dir.path().join("packed.tar.gz"));
    checkout(&workdir);
    pack(&workdir, &built(), &packed).unwrap();
    let build = crate::shelf::build_of("prj_1", "rev_1").unwrap();
    bucket.keep_file(&build, &packed, Some("job_1")).unwrap();
    let elsewhere = dir.path().join("elsewhere");
    assert_eq!(unpack(&as_it_is_there(&build), &elsewhere).unwrap(), built());
    assert_eq!(std::fs::read_to_string(elsewhere.join("index.html")).unwrap(), "<h1>v1</h1>");
    assert_eq!(std::fs::read_to_string(elsewhere.join("node_modules/left-pad/index.js")).unwrap(), "pad");

    pack_folder(&workdir, &packed).unwrap();
    let cache = KeptObject::BuildCache {
        project: weft_domain::ProjectId::parse("prj_1").unwrap(),
        kind: weft_domain::build_cache::CacheKind::Production,
    };
    bucket.keep_file(&cache, &packed, Some("job_1")).unwrap();
    let folder = dir.path().join("cache");
    unpack_folder(&as_it_is_there(&cache), &folder).unwrap();
    assert_eq!(std::fs::read_to_string(folder.join("node_modules/left-pad/index.js")).unwrap(), "pad");
}

/// A build cache (decision 0079): packed with nothing to say what was built, and unpacked in place of a folder.
#[test]
fn packs_and_unpacks_a_folder_with_its_links_and_modes() {
    let dir = TempDir::new("archive-folder");
    let cache = dir.path().join("production");
    checkout(&cache.join("home"));
    let packed = dir.path().join("cache.tar.gz");
    pack_folder(&cache, &packed).unwrap();
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(elsewhere.join("stale"), "from before").unwrap();
    unpack_folder(&packed, &elsewhere).unwrap();
    assert!(!elsewhere.join("stale").exists());
    assert_eq!(std::fs::read_to_string(elsewhere.join("home/index.html")).unwrap(), "<h1>v1</h1>");
    let link = elsewhere.join("home/node_modules/left-pad");
    assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    let tool = std::fs::metadata(elsewhere.join("home/node_modules/.bin/tool")).unwrap();
    assert_eq!(tool.permissions().mode() & 0o777, 0o755);
}

/// An archive of a folder, `app`, whose entry gives it `mode`, and a file in it.
fn with_folder(dir: &Path, mode: u32) -> PathBuf {
    let path = dir.join("folder.tar.gz");
    let mut tar = tar::Builder::new(GzEncoder::new(File::create(&path).unwrap(), Compression::fast()));
    let mut folder = tar::Header::new_gnu();
    folder.set_entry_type(tar::EntryType::Directory);
    folder.set_mode(mode);
    folder.set_size(0);
    tar.append_data(&mut folder, "build/app/", std::io::empty()).unwrap();
    let mut file = tar::Header::new_gnu();
    file.set_mode(0o644);
    file.set_size(2);
    tar.append_data(&mut file, "build/app/package.json", &b"{}"[..]).unwrap();
    tar.into_inner().unwrap().finish().unwrap();
    path
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn an_uploaded_folder_its_owner_may_not_list_comes_out_open_and_leaves_nothing_beside_it() {
    let dir = TempDir::new("agent-archive-open");
    let archive = with_folder(dir.path(), 0o377);
    let into = dir.path().join("checkout");
    unpack_upload(&archive, &into).unwrap();
    let mode = std::fs::metadata(into.join("app")).unwrap().permissions().mode();
    assert_eq!(mode & 0o7777, 0o755, "a folder as a checkout's are: its owner's to list, change and remove");
    assert_eq!(std::fs::read_to_string(into.join("app/package.json")).unwrap(), "{}");
    assert_eq!(names_in(dir.path()), ["checkout", "folder.tar.gz"], "nothing left beside it");
}

#[test]
fn a_cache_with_a_read_only_folder_is_replaced_whole() {
    // Go's module cache is read-only folders. Root changes any folder, so this proves itself where the tests run as a
    // user, as an installed agent does and CI does.
    let dir = TempDir::new("agent-archive-read-only");
    let archive = with_folder(dir.path(), 0o555);
    let into = dir.path().join("cache");
    unpack_folder(&archive, &into).unwrap();
    assert_eq!(
        std::fs::metadata(into.join("app")).unwrap().permissions().mode() & 0o777,
        0o555,
        "as it was packed"
    );
    unpack_folder(&archive, &into).unwrap();
    assert_eq!(std::fs::read_to_string(into.join("app/package.json")).unwrap(), "{}");
    assert_eq!(names_in(dir.path()), ["cache", "folder.tar.gz"], "nothing left beside it");
    weft_folders::remove(&into).unwrap();
}

#[test]
fn a_build_whose_configuration_could_not_be_read_back_is_not_packed() {
    let length = serde_json::to_vec(&built()).unwrap().len() as u64;
    assert!(manifest_of(&built(), length).is_ok());
    let refused = manifest_of(&built(), length - 1).unwrap_err();
    assert_eq!(
        refused.kind(),
        std::io::ErrorKind::InvalidData,
        "never kept, rather than sent again each minute"
    );
}

/// Killed mid-way, an agent leaves archives half fetched, packed or unpacked. The next one starts without them, and with
/// every build and cache they were beside.
#[test]
fn an_agent_starts_without_what_the_last_one_left_unfinished() {
    let data = TempDir::new("archive-unfinished");
    let (builds, cache) = (data.path().join("builds/prj_1"), data.path().join("cache/prj_1"));
    for folder in [builds.join("rev_1"), builds.join(".rev_2.unpacking/build/shut"), cache.join("production")]
    {
        std::fs::create_dir_all(folder).unwrap();
    }
    let shut = builds.join(".rev_2.unpacking/build/shut");
    std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o500)).unwrap();
    let left = [
        builds.join(".rev_2.tar.gz"),
        builds.join("..rev_2.tar.gz.part"),
        builds.join(".rev_1.keeping.tar.gz"),
    ];
    let caches = [cache.join(".production.rev_1.tar.gz"), cache.join(".production.fetched.tar.gz")];
    for file in
        left.iter().chain(&caches).chain(&[builds.join("rev_1.deploy.json"), builds.join("rev_1/.env")])
    {
        std::fs::write(file, "x").unwrap();
    }
    clear_unfinished(data.path());
    assert_eq!(names_in(&builds), ["rev_1", "rev_1.deploy.json"]);
    assert_eq!(names_in(&builds.join("rev_1")), [".env"], "what a build holds is its own");
    assert_eq!(names_in(&cache), ["production"]);
    clear_unfinished(&data.path().join("none-yet"));
}
