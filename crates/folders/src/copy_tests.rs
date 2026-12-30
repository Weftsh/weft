use std::io::Write;
use std::os::unix::fs::{FileExt, MetadataExt, PermissionsExt, symlink};
use std::sync::atomic::{AtomicBool, Ordering};

use weft_testkit::TempDir;

use super::*;

#[test]
fn copies_files_folders_and_links_as_they_are_and_leaves_out_the_rest() {
    let dir = TempDir::new("copy");
    let (from, to) = (dir.path().join("from"), dir.path().join("to"));
    std::fs::create_dir_all(from.join("in/read-only")).unwrap();
    std::fs::write(from.join("in/read-only/tool"), "#!/bin/sh\n").unwrap();
    std::fs::write(from.join("empty"), "").unwrap();
    std::fs::hard_link(from.join("in/read-only/tool"), from.join("same")).unwrap();
    symlink("/etc/passwd", from.join("in/link")).unwrap();
    let mode =
        |path: &Path, mode| std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    // Not by `write_program`: nothing runs this file, and its mode has to be 4755.
    mode(&from.join("in/read-only/tool"), 0o4755);
    mode(&from.join("in/read-only"), 0o555);
    let long_ago = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
    std::fs::File::open(from.join("in/read-only/tool")).unwrap().set_modified(long_ago).unwrap();
    assert!(std::process::Command::new("mkfifo").arg(from.join("pipe")).status().unwrap().success());
    copy(&from, &to, Owner::Kept).unwrap();
    let tool = std::fs::metadata(to.join("in/read-only/tool")).unwrap();
    assert_eq!((tool.mode() & 0o7777, tool.mtime(), tool.nlink()), (0o4755, 1_000_000_000, 2));
    assert_eq!(tool.ino(), std::fs::metadata(to.join("same")).unwrap().ino(), "one file, two names");
    assert_eq!(std::fs::metadata(to.join("in/read-only")).unwrap().mode() & 0o777, 0o555);
    assert_eq!(std::fs::read_link(to.join("in/link")).unwrap(), Path::new("/etc/passwd"));
    assert_eq!(std::fs::read(to.join("empty")).unwrap(), b"");
    assert!(std::fs::symlink_metadata(to.join("pipe")).is_err());
    assert!(copy(&from, &to, Owner::Kept).is_err(), "never into what is there");
    copy(&from, &dir.path().join("mine"), Owner::Caller).unwrap();
    let mine = |path: &str| std::fs::metadata(dir.path().join("mine").join(path)).unwrap().mode() & 0o7777;
    assert_eq!(
        (mine("in/read-only"), mine("in/read-only/tool")),
        (0o755, 0o755),
        "theirs to change, no setuid"
    );
    crate::remove(&to).unwrap();
}

/// A file an app made with `truncate -s 1T` holds nothing: neither does its copy.
#[test]
fn a_file_of_holes_takes_no_room_in_the_copy() {
    let dir = TempDir::new("copy-sparse");
    let (from, to) = (dir.path().join("from"), dir.path().join("to"));
    std::fs::create_dir_all(&from).unwrap();
    let file = std::fs::File::create(from.join("sparse")).unwrap();
    let size = 1u64 << 40;
    file.set_len(size).unwrap();
    file.write_all_at(b"middle", size / 2).unwrap();
    copy(&from, &to, Owner::Kept).unwrap();
    let copied = std::fs::File::open(to.join("sparse")).unwrap();
    let meta = copied.metadata().unwrap();
    assert_eq!(meta.len(), size);
    assert!(meta.blocks() * 512 < 1 << 20, "{} blocks", meta.blocks());
    let mut middle = [0; 6];
    copied.read_exact_at(&mut middle, size / 2).unwrap();
    assert_eq!(&middle, b"middle");
}

/// An app may be running in the folder a run's copy is made of, and change it while it is copied.
#[test]
fn copies_nothing_from_where_a_link_swapped_in_leads() {
    let dir = TempDir::new("copy-swapped");
    let (from, outside) = (dir.path().join("from"), dir.path().join("outside"));
    for folder in [from.join("data"), outside.clone()] {
        std::fs::create_dir_all(folder).unwrap();
    }
    for n in 0..20 {
        std::fs::write(from.join(format!("data/{n}")), "mine").unwrap();
        std::fs::write(outside.join(n.to_string()), "secret").unwrap();
    }
    symlink(&outside, from.join("link")).unwrap();
    struct Done<'a>(&'a AtomicBool);
    impl Drop for Done<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let _done = Done(&done);
        let (stop, folder) = (&done, Folder::open(&from).unwrap());
        scope.spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                let flags = rustix::fs::RenameFlags::EXCHANGE;
                rustix::fs::renameat_with(&folder, "data", &folder, "link", flags).unwrap();
            }
        });
        for n in 0..50 {
            let to = dir.path().join(format!("to-{n}"));
            copy(&from, &to, Owner::Kept).unwrap();
            for name in ["data", "link"] {
                let at = to.join(name);
                if !std::fs::symlink_metadata(&at).is_ok_and(|meta| meta.is_dir()) {
                    continue;
                }
                for file in std::fs::read_dir(&at).unwrap() {
                    assert_eq!(std::fs::read_to_string(file.unwrap().path()).unwrap(), "mine");
                }
            }
        }
    });
}

#[test]
fn copies_no_more_of_a_file_than_it_held_when_it_was_opened() {
    let dir = TempDir::new("copy-grows");
    std::fs::create_dir(dir.path().join("from")).unwrap();
    let path = dir.path().join("from/log");
    std::fs::write(&path, "before").unwrap();
    let from = std::fs::File::open(&path).unwrap();
    let meta = Meta::of(from.as_fd()).unwrap();
    std::fs::File::options().append(true).open(&path).unwrap().write_all(b" and after").unwrap();
    let to = std::fs::File::create(dir.path().join("to")).unwrap();
    let top = Folder::open(dir.path()).unwrap();
    let mut copying = Copying {
        owner: Owner::Kept,
        caller: (geteuid().as_raw(), getegid().as_raw()),
        top: top.as_fd().try_clone_to_owned().unwrap(),
        place: Descent::new(top.as_fd().try_clone_to_owned().unwrap()),
        folders: Vec::new(),
        shares: false,
        linked: HashMap::new(),
    };
    copying.fill(&from, &to, &meta).unwrap();
    assert_eq!(std::fs::read_to_string(dir.path().join("to")).unwrap(), "before");
}
