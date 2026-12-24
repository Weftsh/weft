use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

use weft_testkit::{TempDir, deep_tree};

use super::*;
use crate::copy::{Owner, copy};
use crate::entry::Kind;
use crate::remove::remove;

/// Past what a path may be long, and what a process may have open.
pub(crate) const DEEP: usize = 2_200;

fn mode_of(path: &Path) -> u32 {
    std::fs::symlink_metadata(path).unwrap().permissions().mode() & 0o7777
}

fn set_mode(path: &Path, mode: u32) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn goes_through_and_copies_and_hands_over_a_tree_however_deep_it_is() {
    let dir = TempDir::new("folders-through");
    let (tree, copied) = (dir.path().join("tree"), dir.path().join("copied"));
    deep_tree(&tree, DEEP);
    let small = std::thread::Builder::new().stack_size(128 << 10);
    let work = move || {
        copy(&tree, &copied, Owner::Kept).unwrap();
        let folder = Folder::open(&copied).unwrap();
        folder.set_folders(0o750).unwrap();
        let (mut met, mut longest) = (0, 0);
        folder
            .walk(|entry| {
                (met, longest) = (met + 1, longest.max(entry.path().as_os_str().len()));
                assert_eq!(entry.meta()?.mode, 0o750);
                Ok(Next::In)
            })
            .unwrap();
        assert_eq!((met, longest), (DEEP, DEEP * 2 - 1));
        let owner = Meta::of(folder.at()).unwrap().owner;
        let to = if owner.0 == 0 { (65534, 65534) } else { owner };
        folder.give(to).unwrap();
        folder.walk(|entry| entry.meta().map(|meta| assert_eq!(meta.owner, to)).map(|()| Next::In)).unwrap();
        remove(&copied).unwrap();
        remove(&tree).unwrap();
    };
    small.spawn(work).unwrap().join().unwrap();
}

#[test]
fn opens_every_folder_in_a_tree_and_none_a_link_leads_to() {
    let dir = TempDir::new("folders-modes");
    let (tree, outside) = (dir.path().join("tree"), dir.path().join("outside"));
    std::fs::create_dir_all(tree.join("a/b")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(tree.join("a/file"), "x").unwrap();
    symlink(&outside, tree.join("a/link")).unwrap();
    for (path, mode) in [(tree.join("a/file"), 0o600), (tree.join("a/b"), 0o000), (tree.join("a"), 0o300)] {
        set_mode(&path, mode);
    }
    set_mode(&outside, 0o500);
    Folder::open(&tree).unwrap().set_folders(0o755).unwrap();
    for folder in ["", "a", "a/b"] {
        assert_eq!(mode_of(&tree.join(folder)), 0o755, "{folder:?}");
    }
    assert_eq!(mode_of(&tree.join("a/file")), 0o600, "a file keeps its mode");
    assert_eq!(mode_of(&outside), 0o500, "a folder a link leads to is left as it was");
    set_mode(&outside, 0o755);
}

#[test]
fn says_what_is_in_a_folder_and_goes_only_where_it_is_told() {
    let dir = TempDir::new("folders-walk");
    std::fs::create_dir_all(dir.path().join("in/deeper")).unwrap();
    std::fs::create_dir_all(dir.path().join("past/deeper")).unwrap();
    std::fs::write(dir.path().join("in/deeper/file"), "12345").unwrap();
    symlink("/etc/passwd", dir.path().join("in/link")).unwrap();
    let mut met = Vec::new();
    let top = Folder::open(dir.path()).unwrap();
    top.walk(|entry| {
        let path = entry.path().to_str().unwrap().to_owned();
        let past = path == "past";
        let link = if entry.kind() == Kind::Link { entry.link()? } else { None };
        met.push((path, entry.kind(), link));
        Ok(if past { Next::Past } else { Next::In })
    })
    .unwrap();
    met.sort_by(|a, b| a.0.cmp(&b.0));
    let folder = |path: &str| (path.to_owned(), Kind::Folder, None);
    assert_eq!(
        met,
        [
            folder("in"),
            folder("in/deeper"),
            ("in/deeper/file".to_owned(), Kind::File, None),
            ("in/link".to_owned(), Kind::Link, Some(PathBuf::from("/etc/passwd"))),
            folder("past"),
        ]
    );
    let mut looked = 0;
    top.walk(|_| {
        looked += 1;
        Ok(if looked == 2 { Next::Stop } else { Next::In })
    })
    .unwrap();
    assert_eq!(looked, 2);
}

#[test]
fn reads_and_writes_and_renames_by_plain_paths_and_through_no_link() {
    let dir = TempDir::new("folders-files");
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(outside.join("in")).unwrap();
    std::fs::write(outside.join("secret"), "secret").unwrap();
    let tree = dir.path().join("tree");
    std::fs::create_dir_all(&tree).unwrap();
    symlink(&outside, tree.join("out")).unwrap();
    symlink(outside.join("secret"), tree.join("secret")).unwrap();
    let folder = Folder::open(&tree).unwrap();
    folder.write("app/.next/page", b"<h1>", Some(1_700_000_000_000)).unwrap();
    assert_eq!(folder.read("app/.next/page", 4).unwrap(), b"<h1>");
    assert_eq!(std::fs::metadata(tree.join("app/.next/page")).unwrap().mtime(), 1_700_000_000);
    assert_eq!(folder.read("app/.next/page", 3).unwrap_err().kind(), ErrorKind::FileTooLarge);
    for path in
        ["out/secret", "secret", "app", "app/none", "../outside/secret", "app//x", "./x", "/etc/hosts", ""]
    {
        assert!(folder.read(path, 100).is_err(), "{path:?} was read");
    }
    for path in ["out/new", "out/in/new", "../new", "app/../../new"] {
        assert!(folder.write(path, b"x", None).is_err(), "{path:?} was written");
        assert!(folder.rename("app/.next/page", path).is_err(), "{path:?} was moved to");
    }
    folder.write("secret", b"mine", None).unwrap();
    assert!(folder.write_for("out/new", b"x", None).is_err(), "only a file here");
    folder.rename("app/.next/page", "app/page").unwrap();
    assert_eq!(folder.read("app/page", 100).unwrap(), b"<h1>");
    assert!(folder.remove("out/in").is_err(), "nothing is removed through a link");
    folder.remove("out").unwrap();
    assert_eq!(std::fs::read_to_string(outside.join("secret")).unwrap(), "secret", "replaced, not followed");
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 2, "nothing written or removed there");
}

/// The machine gives a process id again, so a process that was killed may have left files under this one's names.
#[test]
fn writes_past_what_a_killed_process_with_the_same_id_left_and_into_none_of_it() {
    let dir = TempDir::new("folders-left");
    let folder = Folder::open(dir.path()).unwrap();
    let left = |n: u32| dir.path().join(format!(".apps.json.weft-{}-{n}", std::process::id()));
    // More than the writes of this program's other tests take, should they run in this process too.
    for n in 0..200 {
        std::fs::write(left(n), "left").unwrap();
    }
    folder.write("apps.json", b"one", None).unwrap();
    assert_eq!(folder.read("apps.json", 100).unwrap(), b"one");
    folder.write_for("apps.json", b"two", None).unwrap();
    assert_eq!(folder.read("apps.json", 100).unwrap(), b"two");
    for n in 0..200 {
        assert_eq!(std::fs::read_to_string(left(n)).unwrap(), "left", "{n}");
    }
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 201, "and nothing of its own stays");
}

#[test]
fn never_waits_on_a_pipe() {
    let dir = TempDir::new("folders-pipe");
    let made = std::process::Command::new("mkfifo").arg(dir.path().join("pipe")).status().unwrap();
    assert!(made.success());
    assert!(Folder::open(dir.path()).unwrap().read("pipe", 10).is_err());
}

#[test]
fn says_where_an_open_file_is_whatever_it_was_opened_through() {
    let dir = TempDir::new("folders-path");
    let real = std::fs::canonicalize(dir.path()).unwrap();
    std::fs::write(real.join("file"), "x").unwrap();
    symlink("file", real.join("link")).unwrap();
    assert_eq!(path_of(&File::open(real.join("link")).unwrap()).unwrap(), real.join("file"));
}

/// An image's own `etc` may be a link: to a folder of the image, wherever it seems to lead on the server.
#[cfg(target_os = "linux")]
#[test]
fn finds_a_folder_in_a_filesystem_as_a_process_whose_root_it_is_would() {
    let dir = TempDir::new("folders-root");
    let (root, outside) = (dir.path().join("root"), dir.path().join("outside"));
    std::fs::create_dir_all(root.join("srv/etc")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    let real = std::fs::canonicalize(&root).unwrap();
    let found = |name: &str| crate::folder_in_root(&root, name).and_then(|folder| path_of(&folder));
    assert_eq!(found("etc").unwrap(), real.join("etc"), "made where it is missing");
    symlink("/srv/etc", root.join("absolute")).unwrap();
    symlink("../../../srv/etc", root.join("climbing")).unwrap();
    symlink(std::fs::canonicalize(&outside).unwrap(), root.join("outside")).unwrap();
    symlink("../outside", root.join("beside")).unwrap();
    assert_eq!(found("absolute").unwrap(), real.join("srv/etc"));
    assert_eq!(found("climbing").unwrap(), real.join("srv/etc"));
    for leading_out in ["outside", "beside"] {
        assert!(found(leading_out).is_err(), "{leading_out} led out of the image");
    }
}

/// The kernel follows a `..` below a root only while nothing on the whole machine is renamed, and answers "try again".
#[cfg(target_os = "linux")]
#[test]
fn finds_it_while_something_else_on_the_server_is_renamed_again_and_again() {
    let dir = TempDir::new("folders-root-busy");
    let root = dir.path().join("root");
    std::fs::create_dir_all(root.join("srv/etc")).unwrap();
    symlink("../../../srv/etc", root.join("etc")).unwrap();
    let (one, other) = (dir.path().join("one"), dir.path().join("other"));
    std::fs::write(&one, "").unwrap();
    let done = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                std::fs::rename(&one, &other).unwrap();
                std::fs::rename(&other, &one).unwrap();
            }
        });
        let refused = (0..20_000).find_map(|_| crate::folder_in_root(&root, "etc").err());
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(refused.is_none(), "{refused:?}");
    });
}
