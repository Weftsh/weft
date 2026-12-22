use std::os::unix::fs::{MetadataExt, symlink};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use weft_testkit::TempDir;

use super::*;
use crate::archive::{pack_folder, unpack_upload};

/// `work` done while `beside` runs over and over: what an app may do in its own folder as the agent reads it.
fn while_an_app(beside: impl Fn() + Send, work: impl FnOnce()) {
    struct Done<'a>(&'a AtomicBool);
    impl Drop for Done<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let _done = Done(&done);
        let stop = &done;
        scope.spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                beside();
            }
        });
        work();
    });
}

/// An app's `folder`, whose `data` it swaps, as fast as it can, for a link to what it may not read, while `work` is
/// done: whatever copies the folder holds only the app's own words, which this looks for in the folder it answers.
pub(crate) fn never_reads_through_a_swapped_link(dir: &Path, work: impl Fn(&Path) -> PathBuf) {
    let (folder, outside) = (dir.join("app"), dir.join("outside"));
    for (at, word) in [(folder.join("data"), "mine"), (outside.clone(), "secret")] {
        std::fs::create_dir_all(&at).unwrap();
        (0..20).for_each(|n| std::fs::write(at.join(n.to_string()), word).unwrap());
    }
    symlink(&outside, folder.join("link")).unwrap();
    let top = std::fs::File::open(&folder).unwrap();
    let swap = || {
        let flags = rustix::fs::RenameFlags::EXCHANGE;
        rustix::fs::renameat_with(&top, "data", &top, "link", flags).unwrap();
    };
    while_an_app(swap, || {
        for _ in 0..40 {
            let copy = work(&folder);
            for name in ["data", "link"] {
                let at = copy.join(name);
                if std::fs::symlink_metadata(&at).is_ok_and(|meta| meta.is_dir()) {
                    for file in std::fs::read_dir(&at).unwrap() {
                        assert_eq!(std::fs::read_to_string(file.unwrap().path()).unwrap(), "mine");
                    }
                }
            }
        }
    });
}

#[test]
fn packs_nothing_from_where_a_link_swapped_in_leads() {
    let dir = TempDir::new("pack-swapped");
    let (archive, unpacked) = (dir.path().join("app.tar.gz"), dir.path().join("unpacked"));
    never_reads_through_a_swapped_link(dir.path(), |folder| {
        pack_folder(folder, &archive).unwrap();
        unpack_upload(&archive, &unpacked).unwrap();
        unpacked.clone()
    });
}

#[test]
fn keeps_whole_what_comes_after_a_file_that_grows_and_shrinks_meanwhile() {
    let dir = TempDir::new("pack-grows");
    let (folder, archive, unpacked) =
        (dir.path().join("app"), dir.path().join("app.tar.gz"), dir.path().join("unpacked"));
    std::fs::create_dir_all(folder.join("deeper")).unwrap();
    std::fs::write(folder.join("deeper/after"), "whole").unwrap();
    let log = std::fs::File::create(folder.join("log")).unwrap();
    let line = [b'x'; 32 << 10];
    let write = || {
        log.set_len(0).unwrap();
        log.write_all_at(&line, 0).unwrap();
    };
    while_an_app(write, || {
        for _ in 0..100 {
            pack_folder(&folder, &archive).unwrap();
            unpack_upload(&archive, &unpacked).unwrap();
            assert_eq!(std::fs::read_to_string(unpacked.join("deeper/after")).unwrap(), "whole");
        }
    });
}

/// A server that listens on a socket in its own folder leaves it there.
#[test]
fn leaves_out_a_socket_and_keeps_the_rest() {
    let dir = TempDir::new("pack-socket");
    let (folder, archive, unpacked) =
        (dir.path().join("app"), dir.path().join("app.tar.gz"), dir.path().join("unpacked"));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("server.js"), "listen()").unwrap();
    let _socket = UnixListener::bind(folder.join("app.sock")).unwrap();
    pack_folder(&folder, &archive).unwrap();
    unpack_upload(&archive, &unpacked).unwrap();
    assert_eq!(std::fs::read_to_string(unpacked.join("server.js")).unwrap(), "listen()");
    assert!(std::fs::symlink_metadata(unpacked.join("app.sock")).is_err());
}

/// More stretches than a header says, so the rest are said after it (21 at a time), and a hole at each end.
#[test]
fn a_file_with_holes_is_packed_as_what_it_stores_and_comes_back_the_same() {
    const APART: u64 = 1 << 20;
    let dir = TempDir::new("pack-holes");
    let (folder, archive, unpacked) =
        (dir.path().join("app"), dir.path().join("app.tar.gz"), dir.path().join("unpacked"));
    std::fs::create_dir_all(&folder).unwrap();
    let file = File::create(folder.join("database")).unwrap();
    file.set_len(60 * APART).unwrap();
    for n in 1..60 {
        file.write_all_at(format!("page {n}").as_bytes(), n * APART).unwrap();
    }
    std::fs::write(folder.join("database-after"), "whole").unwrap();
    pack_folder(&folder, &archive).unwrap();
    assert!(std::fs::metadata(&archive).unwrap().len() < 16 << 10, "zeros were packed");
    unpack_upload(&archive, &unpacked).unwrap();
    let (was, is) = (file.metadata().unwrap(), std::fs::metadata(unpacked.join("database")).unwrap());
    assert_eq!(is.len(), was.len());
    assert!(is.blocks() <= was.blocks(), "{} blocks, of {}", is.blocks(), was.blocks());
    let (read, packed) = (std::fs::read(unpacked.join("database")), std::fs::read(folder.join("database")));
    assert!(read.unwrap() == packed.unwrap(), "not the file that was packed");
    assert_eq!(std::fs::read_to_string(unpacked.join("database-after")).unwrap(), "whole");
}

#[test]
fn packs_the_rest_of_a_file_in_too_many_stretches_whole() {
    let dir = TempDir::new("pack-stretches");
    let file = File::create(dir.path().join("file")).unwrap();
    let apart = 1 << 20;
    (0..5).for_each(|n| file.write_all_at(b"x", n * apart).unwrap());
    let size = file.metadata().unwrap().len();
    let all = stretches(&file, size, 10).unwrap();
    assert_eq!(
        (all.len(), all.first().map(|(start, _)| *start), all.last()),
        (6, Some(0), Some(&(size, size)))
    );
    let some = stretches(&file, size, 3).unwrap();
    assert_eq!(some.get(2..), Some([(2 * apart, size), (size, size)].as_slice()));
}

/// Its app cut it to 100 bytes since its size was read, and may write on right after them before the next look: with a
/// first stretch of 100, `tar` refuses the entry that says both, and the whole kept build with it.
#[test]
fn a_file_cut_short_meanwhile_is_still_packed_in_whole_blocks() {
    let dir = TempDir::new("pack-cut");
    let file = File::create(dir.path().join("file")).unwrap();
    file.write_all_at(&[b'x'; 100], 0).unwrap();
    let size = 1 << 20;
    assert_eq!(stretches(&file, size, 10).unwrap(), [(0, 512), (size, size)]);
    assert_eq!(stretches(&file, 100, 10).unwrap(), [(0, 100), (100, 100)], "and never past its size");
}

#[test]
fn reads_a_file_that_shrank_as_long_as_it_was() {
    let dir = TempDir::new("pack-shrank");
    let path = dir.path().join("file");
    std::fs::write(&path, "0123").unwrap();
    let file = File::open(&path).unwrap();
    let mut read = Vec::new();
    Stored::new(&file, &[(0, 2), (3, 7)]).read_to_end(&mut read).unwrap();
    assert_eq!(read, b"013\0\0\0");
}

#[test]
fn says_which_path_is_too_long_to_keep() {
    let dir = TempDir::new("pack-long");
    let (folder, archive) = (dir.path().join("app"), dir.path().join("app.tar.gz"));
    weft_testkit::deep_tree(&folder, 2_200);
    let refused = pack_folder(&folder, &archive).unwrap_err().to_string();
    weft_folders::remove(&folder).unwrap();
    assert!(refused.contains("a path longer than 3840 bytes"), "{refused}");
}
