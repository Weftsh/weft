use weft_contracts::{AgentLogLine, WHOLE_LOG_DIR};
use weft_domain::Timestamp;
use weft_testkit::TempDir;

use super::{LIMITS, Limits, files, keep, keep_within, past_keeping};

const DAY: u64 = 86_400_000;

fn line(project: &str, at: u64, text: &str) -> AgentLogLine {
    AgentLogLine {
        project: project.to_owned(),
        revision: "rev_1".to_owned(),
        process: "web".to_owned(),
        at,
        text: text.to_owned(),
    }
}

/// Every line kept for `project` on the server, in the order its files and lines hold them.
fn kept(data: &TempDir, project: &str) -> Vec<String> {
    let dir = data.path().join(WHOLE_LOG_DIR).join(project);
    files(&dir)
        .iter()
        .flat_map(|(_, _, path)| {
            let text = std::fs::read_to_string(path).unwrap();
            text.lines()
                .map(|json| serde_json::from_str::<AgentLogLine>(json).unwrap().text)
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn appends_each_line_to_its_own_projects_whole_log() {
    let data = TempDir::new("whole-log");
    let now = Timestamp::from_millis(10_000);
    keep(data.path(), &[line("prj_a", 1, "one"), line("prj_b", 2, "other"), line("prj_a", 3, "two")], now)
        .unwrap();
    keep(data.path(), &[line("prj_a", 4, "three")], now).unwrap();
    assert_eq!(kept(&data, "prj_a"), ["one", "two", "three"]);
    assert_eq!(kept(&data, "prj_b"), ["other"]);
    // The first file is named for its first line's time.
    let names: Vec<_> =
        files(&data.path().join(WHOLE_LOG_DIR).join("prj_a")).into_iter().map(|f| f.0).collect();
    assert_eq!(names, [1]);
}

#[test]
fn leaves_out_a_line_whose_project_names_a_folder() {
    let data = TempDir::new("whole-log-escape");
    let now = Timestamp::from_millis(10_000);
    keep(data.path(), &[line("../../etc", 1, "escape"), line("", 2, "nothing"), line("prj_a", 3, "ok")], now)
        .unwrap();
    let mut written: Vec<_> = std::fs::read_dir(data.path().join(WHOLE_LOG_DIR))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    written.sort();
    assert_eq!(written, ["prj_a"]);
    assert!(!data.path().join("etc").exists());
}

#[test]
fn starts_a_new_file_once_the_newest_is_full_and_lets_the_oldest_go_past_its_size() {
    let data = TempDir::new("whole-log-roll");
    let limits = Limits { file_bytes: 200, kept_bytes: 600, kept_ms: 365 * DAY };
    let now = Timestamp::from_millis(DAY);
    for n in 0..40u64 {
        let text = format!("line {n:02} {}", "x".repeat(40));
        keep_within(data.path(), &[line("prj_a", 1_000 + n, &text)], now, limits).unwrap();
    }
    let dir = data.path().join(WHOLE_LOG_DIR).join("prj_a");
    let files = files(&dir);
    assert!(files.len() > 1, "{files:?}");
    let total: u64 = files.iter().map(|(_, size, _)| size).sum();
    assert!(total <= 600 + 200, "{total} bytes kept: {files:?}");
    let lines = kept(&data, "prj_a");
    // The newest lines stay, in order; the oldest went with their files.
    assert!(lines.last().unwrap().starts_with("line 39 "), "{lines:?}");
    assert!(!lines.iter().any(|l| l.starts_with("line 00 ")), "{lines:?}");
    let mut sorted = lines.clone();
    sorted.sort();
    assert_eq!(lines, sorted);
}

#[test]
fn a_clock_gone_back_writes_after_the_newest_file_and_never_into_a_full_one() {
    let data = TempDir::new("whole-log-clock");
    let limits = Limits { file_bytes: 10, kept_bytes: 1_000_000, kept_ms: 365 * DAY };
    let now = Timestamp::from_millis(DAY);
    keep_within(data.path(), &[line("prj_a", 5_000, "first, filling its file")], now, limits).unwrap();
    keep_within(data.path(), &[line("prj_a", 4_000, "from a clock gone back")], now, limits).unwrap();
    let names: Vec<_> =
        files(&data.path().join(WHOLE_LOG_DIR).join("prj_a")).into_iter().map(|f| f.0).collect();
    assert_eq!(names, [5_000, 5_001]);
    assert_eq!(kept(&data, "prj_a"), ["first, filling its file", "from a clock gone back"]);
}

#[test]
fn lets_go_of_files_whose_lines_are_all_past_keeping_and_never_the_newest() {
    let limits = Limits { file_bytes: 100, kept_bytes: 1_000, kept_ms: 14 * DAY };
    let now = 30 * DAY;
    // Files started on days 1, 10 and 20: the first holds lines up to day 10, past 14 days; the second up to day 20.
    let files = [(DAY, 10), (10 * DAY, 10), (20 * DAY, 10)];
    assert_eq!(past_keeping(&files, now, limits), 1);
    // Thirty days later all are past keeping, but the newest is kept.
    assert_eq!(past_keeping(&files, 60 * DAY, limits), 2);
    // By size: the oldest go until the rest fit.
    let big = [(28 * DAY, 600), (29 * DAY, 300), (29 * DAY + 1, 300)];
    assert_eq!(past_keeping(&big, now, limits), 1);
    assert_eq!(past_keeping(&[(DAY, 5_000)], now, limits), 0);
    assert_eq!(past_keeping(&[], now, limits), 0);
}

/// A line that waits to be sent joins this log once it is, so one let go of unsent is one this log would have let go of
/// too.
#[test]
fn no_line_is_let_go_of_unsent_that_would_be_kept_here_once_sent() {
    let data = TempDir::new("whole-log-waiting");
    let output = data.path().join("web.log");
    std::fs::write(&output, "the first\n").unwrap();
    // As long an output as a project keeps: a hole after its first line, which takes none of the disk.
    let grow =
        |bytes: u64| std::fs::File::options().write(true).open(&output).unwrap().set_len(bytes).unwrap();
    grow(LIMITS.kept_bytes);
    assert_eq!(weft_os::output::read(&output, 0), ("the first\n".to_owned(), 10));
    grow(LIMITS.kept_bytes + 1);
    let (text, _) = weft_os::output::read(&output, 0);
    assert!(text.starts_with("weft: 1 KB of this output is missing here"), "{text}");
}

#[test]
fn reads_no_link_as_one_of_its_files() {
    let data = TempDir::new("whole-log-link");
    let dir = data.path().join(WHOLE_LOG_DIR).join("prj_a");
    std::fs::create_dir_all(&dir).unwrap();
    std::os::unix::fs::symlink("/etc/hostname", dir.join("1.jsonl")).unwrap();
    std::fs::write(dir.join("notes.txt"), "not a file of lines").unwrap();
    assert!(files(&dir).is_empty());
    keep(data.path(), &[line("prj_a", 2, "after")], Timestamp::from_millis(3)).unwrap();
    assert_eq!(kept(&data, "prj_a"), ["after"]);
    assert!(std::fs::symlink_metadata(dir.join("1.jsonl")).unwrap().file_type().is_symlink());
}
