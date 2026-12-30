use std::io::Cursor;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::Duration;

use weft_testkit::{TempDir, time_that_ran::Limit};

use super::*;

/// More than any buffer between the two holds.
fn long() -> Vec<u8> {
    (0..5 * PIECE).map(|n| (n % 251) as u8).collect()
}

/// `long`, which says so once it has been taken to its end and then ends as `ending` does.
fn answer(ending: Result<usize>) -> (Box<dyn Read + Send>, Receiver<()>) {
    struct Says(Cursor<Vec<u8>>, SyncSender<()>, Option<Result<usize>>);
    impl Read for Says {
        fn read(&mut self, into: &mut [u8]) -> Result<usize> {
            let read = self.0.read(into)?;
            if read > 0 {
                return Ok(read);
            }
            let _ = self.1.try_send(());
            self.2.take().unwrap_or(Ok(0))
        }
    }
    let (say, said) = sync_channel(1);
    (Box::new(Says(Cursor::new(long()), say, Some(ending))), said)
}

#[test]
fn takes_an_answer_whole_before_any_of_it_is_read_and_leaves_no_file_to_find() {
    let folder = TempDir::new("cli-ahead");
    let file = nameless(folder.path()).unwrap();
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
    let on_disk = file.try_clone().unwrap();
    let (answer, taken) = answer(Ok(0));
    let mut ahead = kept_in(Some(file), answer);
    Limit::of(Duration::from_secs(5)).recv(&taken).unwrap();
    assert_eq!(on_disk.metadata().unwrap().len(), long().len() as u64, "on disk, not in memory");
    let mut read = Vec::new();
    ahead.read_to_end(&mut read).unwrap();
    assert!(read == long());
    assert_eq!(on_disk.metadata().unwrap().len(), 0, "and the disk has its room back");
}

#[test]
fn a_disk_with_no_room_or_no_disk_at_all_costs_no_line() {
    let folder = TempDir::new("cli-ahead-full");
    std::fs::write(folder.path().join("read-only"), "").unwrap();
    // One nothing can be written to, as on a disk with no room left.
    for file in [File::open(folder.path().join("read-only")).ok(), None] {
        let (answer, taken) = answer(Ok(0));
        let mut read = Vec::new();
        kept_in(file, answer).read_to_end(&mut read).unwrap();
        assert!(read == long());
        Limit::of(Duration::from_secs(5)).recv(&taken).unwrap();
    }
}

#[test]
fn an_answer_that_breaks_off_is_read_as_far_as_it_went_and_then_said_to_have() {
    let (answer, _) = answer(Err(std::io::Error::other("connection reset")));
    let mut ahead = read_ahead(answer);
    let mut read = Vec::new();
    assert_eq!(ahead.read_to_end(&mut read).unwrap_err().to_string(), "connection reset");
    assert!(read == long());
    assert_eq!(ahead.read(&mut [0; 8]).unwrap(), 0, "and does not wait for more");
}

/// `weft logs --whole | head` reads no further, and there may be far more.
#[test]
fn an_answer_nobody_reads_any_more_is_let_go() {
    struct Endless(SyncSender<()>);
    impl Read for Endless {
        fn read(&mut self, into: &mut [u8]) -> Result<usize> {
            into.fill(b'a');
            Ok(into.len())
        }
    }
    impl Drop for Endless {
        fn drop(&mut self) {
            let _ = self.0.try_send(());
        }
    }
    let (letting_go, let_go) = sync_channel(1);
    let mut ahead = kept_in(None, Box::new(Endless(letting_go)));
    ahead.read_exact(&mut [0; 8]).unwrap();
    drop(ahead);
    Limit::of(Duration::from_secs(5)).recv(&let_go).unwrap();
}
