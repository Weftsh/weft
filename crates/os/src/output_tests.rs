use std::io::Write;
use std::path::PathBuf;

use weft_testkit::TempDir;

use super::*;

/// An output of `lines` lines of 100 bytes each, `line <n>` and dots.
fn printed(dir: &TempDir, lines: usize) -> PathBuf {
    let path = dir.path().join("app.log");
    add(&path, 0..lines);
    path
}

fn line(n: usize) -> String {
    format!("{:.<99}\n", format!("line {n} "))
}

fn add(path: &Path, lines: std::ops::Range<usize>) {
    let text: String = lines.map(line).collect();
    File::options().create(true).append(true).open(path).unwrap().write_all(text.as_bytes()).unwrap();
}

/// Reads to the end from `from`, as the agent does, turn by turn: what came, and where the next read starts.
fn all(path: &Path, mut from: u64) -> (String, u64) {
    let mut read_so_far = String::new();
    loop {
        let (text, next) = read(path, from);
        if next == from {
            return (read_so_far, next);
        }
        read_so_far.push_str(&text);
        from = next;
    }
}

#[test]
fn an_output_taken_as_it_grows_never_takes_more_of_the_disk_than_its_end_and_loses_no_line() {
    let dir = TempDir::new("os-output-taken");
    let path = dir.path().join("app.log");
    let (mut from, mut seen) = (0, String::new());
    // Twelve megabytes, two at a time.
    for turn in 0..6 {
        add(&path, turn * 20_000..(turn + 1) * 20_000);
        let (text, next) = all(&path, from);
        seen.push_str(&text);
        from = next;
        let held = size(&path).unwrap();
        assert!(held <= TAKEN + KEPT + CHUNK, "turn {turn}: {held} bytes of the disk");
    }
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 12_000_000, "every offset is what it was");
    assert_eq!(seen, (0..120_000).map(line).collect::<String>());
    assert!(tail(&path).ends_with(line(119_999).trim_end()));
}

#[test]
fn the_oldest_goes_once_more_waits_than_is_kept_and_a_line_says_how_much() {
    let dir = TempDir::new("os-output-waiting");
    let path = printed(&dir, 30_000);
    let (text, next) = read_holding(&path, 200, 1_000_050);
    let mut lines = text.lines();
    let said = lines.next().unwrap();
    assert_eq!(
        said,
        "weft: 1953 KB of this output is missing here: more was printed than could be sent in time"
    );
    assert_eq!(lines.next().unwrap(), line(20_000).trim_end(), "from a whole line on");
    assert_eq!(next, 3_000_000);
    // Not sent after all: asked again from where it was, the same is said, never the zeros of what went.
    let (again, _) = read_holding(&path, 200, 1_000_050);
    assert_eq!(again, text);
    assert!(size(&path).unwrap() < 1_100_000);
    // An agent that forgot how far it had got reads what is left, from a whole line on.
    let (left, _) = all(&path, 0);
    assert!(!left.contains('\0'));
    assert!(left.starts_with("line ") && left.ends_with(&line(29_999)));
}

#[test]
fn a_line_still_being_written_waits_and_a_file_started_again_is_read_from_its_start() {
    let dir = TempDir::new("os-output-lines");
    let path = dir.path().join("app.log");
    std::fs::write(&path, "one\ntwo\nthr").unwrap();
    assert_eq!(read(&path, 0), ("one\ntwo\n".to_owned(), 8));
    assert_eq!(read(&path, 8), (String::new(), 8));
    std::fs::write(&path, "new\n").unwrap();
    assert_eq!(read(&path, 8), ("new\n".to_owned(), 4));
    assert_eq!(read(&dir.path().join("none.log"), 3), (String::new(), 3));
    assert_eq!(size(&dir.path().join("none.log")), None);
}

#[test]
fn a_cut_end_begins_at_a_line_never_inside_one() {
    // The rest of a line whose beginning was cut may be the rest of a secret nobody knows to take out.
    let secret = "s3cret-".repeat(1_000);
    let long = format!("password {secret}\nit failed\nbye\n");
    assert_eq!(ending(long.as_bytes()), "it failed\nbye");
    let dir = TempDir::new("os-output-tail");
    let path = dir.path().join("app.log");
    std::fs::write(&path, &long).unwrap();
    assert_eq!(tail(&path), "it failed\nbye");
    // One long line and nothing else: said, not shown.
    assert_eq!(ending(secret.as_bytes()), "(its last line is longer than 4096 bytes)");
    // Exactly the tail after a line's end is whole, and an output short enough is all there.
    let whole = "x".repeat(TAIL);
    assert_eq!(ending(format!("y\n{whole}").as_bytes()), whole);
    assert_eq!(ending(whole.as_bytes()), whole);
    assert_eq!(ending(b" one\ntwo \n"), "one\ntwo");
}
