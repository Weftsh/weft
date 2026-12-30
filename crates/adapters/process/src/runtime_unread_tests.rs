use super::*;

/// A link that points to itself: no user can read it, root neither.
#[test]
fn does_not_start_while_a_record_is_there_that_it_cannot_read_and_touches_nothing_till_then() {
    let (first, dir) = runtime();
    first.start(&spec("p.r.web", "echo up; sleep 60; :", &dir)).unwrap();
    first.start(&spec("p.r.older", "sleep 60; :", &dir)).unwrap();
    eventually(|| first.output_tail("p.r.web") == "up" && alive("p.r.older"));
    first.hand_over();
    drop(first);
    let (run, record) = (dir.path().join("run"), dir.path().join("run/p.r.web.pid"));
    // One that would be stopped, as an older runtime's is, had it been looked at alone.
    std::fs::write(run.join("p.r.older.pid"), recorded(&dir, "p.r.older")).unwrap();
    let (held, there) = (std::fs::read(&record).unwrap(), kept(&dir));
    std::fs::remove_file(&record).unwrap();
    std::os::unix::fs::symlink(&record, &record).unwrap();
    let said = ProcessRuntime::new(&run).expect_err("it started without the record").to_string();
    assert!(said.contains("run/p.r.web.pid") && said.contains("stop its process and remove it"), "{said}");
    assert_eq!((kept(&dir), std::fs::read_link(&record).unwrap()), (there, record.clone()));
    assert!(alive("p.r.older") && alive("p.r.web"), "a process was stopped");
    std::fs::remove_file(&record).unwrap();
    std::fs::write(&record, held).unwrap();
    let next = ProcessRuntime::new(&run).unwrap();
    assert_eq!(next.processes().unwrap(), [("p.r.web".to_owned(), ProcessStatus::Running)]);
    assert_eq!(next.output_tail("p.r.web"), "up");
}
