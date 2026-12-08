use std::os::unix::fs::{PermissionsExt, symlink};

use weft_domain::{ConfigKind, DeploySpec};
use weft_testkit::TempDir;

use super::*;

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
