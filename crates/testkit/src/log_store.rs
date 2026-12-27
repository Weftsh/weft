//! The `LogStore` contract: `weft_testkit::log_store_contract!((store, guard))`.

use weft_domain::{ProjectId, Timestamp};
use weft_ports::{
    BUILD_PROCESS, KEPT_BUILD_LINES, KEPT_BUILDS, KEPT_LOG_LINES, LogLine, LogStore, NewLogLine,
};

fn project(id: &str) -> ProjectId {
    ProjectId::parse(id).unwrap()
}

pub fn line(text: &str, at: u64) -> NewLogLine {
    NewLogLine {
        revision: "rev_1".to_owned(),
        process: "web".to_owned(),
        at: Timestamp::from_millis(at),
        text: text.to_owned(),
    }
}

/// A line of a revision's build output.
pub fn build_line(revision: &str, text: &str, at: u64) -> NewLogLine {
    NewLogLine {
        revision: revision.to_owned(),
        process: BUILD_PROCESS.to_owned(),
        at: Timestamp::from_millis(at),
        text: text.to_owned(),
    }
}

fn texts(lines: &[LogLine]) -> Vec<&str> {
    lines.iter().map(|l| l.text.as_str()).collect()
}

pub async fn keeps_lines_in_order_with_rising_numbers(store: &impl LogStore) {
    let shop = project("prj_shop");
    store.append(&shop, vec![line("one", 1), line("two", 2)]).await.unwrap();
    store.append(&shop, vec![line("three", 3)]).await.unwrap();
    let all = store.tail(&shop, 10).await.unwrap();
    assert_eq!(texts(&all), ["one", "two", "three"]);
    assert!(all.windows(2).all(|pair| pair[0].seq < pair[1].seq));
    assert_eq!(
        (all[0].revision.as_str(), all[0].process.as_str(), all[0].at.as_millis()),
        ("rev_1", "web", 1)
    );
}

pub async fn gives_the_newest_lines_and_what_came_after_a_line(store: &impl LogStore) {
    let shop = project("prj_shop");
    store.append(&shop, (1..=5).map(|n| line(&format!("line {n}"), n)).collect()).await.unwrap();
    let newest = store.tail(&shop, 2).await.unwrap();
    assert_eq!(texts(&newest), ["line 4", "line 5"]);
    let all = store.tail(&shop, 10).await.unwrap();
    let after_second = store.after(&shop, all[1].seq, 2).await.unwrap();
    assert_eq!(texts(&after_second), ["line 3", "line 4"]);
    assert!(store.after(&shop, all[4].seq, 10).await.unwrap().is_empty());
}

pub async fn keeps_projects_apart(store: &impl LogStore) {
    store.append(&project("prj_a"), vec![line("for a", 1)]).await.unwrap();
    store.append(&project("prj_b"), vec![line("for b", 1)]).await.unwrap();
    assert_eq!(texts(&store.tail(&project("prj_a"), 10).await.unwrap()), ["for a"]);
    assert_eq!(texts(&store.after(&project("prj_b"), 0, 10).await.unwrap()), ["for b"]);
}

pub async fn drops_the_oldest_lines_beyond_what_it_keeps(store: &impl LogStore) {
    let shop = project("prj_shop");
    let total = KEPT_LOG_LINES + 10;
    for start in (0..total).step_by(1_000) {
        let batch =
            (start..(start + 1_000).min(total)).map(|n| line(&format!("line {n}"), n as u64)).collect();
        store.append(&shop, batch).await.unwrap();
    }
    let kept = store.after(&shop, 0, total).await.unwrap();
    assert_eq!(kept.len(), KEPT_LOG_LINES);
    assert_eq!(kept[0].text, "line 10");
}

pub async fn keeps_each_builds_output_with_its_revision(store: &impl LogStore) {
    let shop = project("prj_shop");
    let lines =
        vec![build_line("rev_1", "installing", 1), line("listening", 2), build_line("rev_2", "compiling", 3)];
    store.append(&shop, lines).await.unwrap();
    store.append(&shop, vec![build_line("rev_1", "built", 4)]).await.unwrap();
    let first = store.build_log(&shop, "rev_1", 0, 100).await.unwrap();
    assert_eq!(texts(&first), ["installing", "built"]);
    assert!(first.windows(2).all(|pair| pair[0].seq < pair[1].seq));
    assert_eq!(
        (first[0].revision.as_str(), first[0].process.as_str(), first[0].at.as_millis()),
        ("rev_1", BUILD_PROCESS, 1)
    );
    assert_eq!(texts(&store.build_log(&shop, "rev_1", first[0].seq, 100).await.unwrap()), ["built"]);
    assert_eq!(texts(&store.build_log(&shop, "rev_1", 0, 1).await.unwrap()), ["installing"]);
    assert_eq!(texts(&store.build_log(&shop, "rev_2", 0, 100).await.unwrap()), ["compiling"]);
    // In the project's stream too, in the order sent.
    assert_eq!(
        texts(&store.tail(&shop, 10).await.unwrap()),
        ["installing", "listening", "compiling", "built"]
    );
    assert!(store.build_log(&shop, "rev_3", 0, 100).await.unwrap().is_empty());
    assert!(store.build_log(&project("prj_other"), "rev_1", 0, 100).await.unwrap().is_empty());
}

pub async fn keeps_the_newest_lines_of_each_build(store: &impl LogStore) {
    let shop = project("prj_shop");
    let total = KEPT_BUILD_LINES + 10;
    for start in (0..total).step_by(1_000) {
        let batch = (start..(start + 1_000).min(total))
            .map(|n| build_line("rev_1", &format!("line {n}"), n as u64))
            .collect();
        store.append(&shop, batch).await.unwrap();
    }
    let kept = store.build_log(&shop, "rev_1", 0, total).await.unwrap();
    assert_eq!(kept.len(), KEPT_BUILD_LINES);
    assert_eq!(kept[0].text, "line 10");
}

pub async fn keeps_the_builds_written_to_last(store: &impl LogStore) {
    let shop = project("prj_shop");
    for n in 0..KEPT_BUILDS {
        store.append(&shop, vec![build_line(&format!("rev_{n}"), "built", n as u64)]).await.unwrap();
    }
    // Written to again, the first build is newer than the second.
    store.append(&shop, vec![build_line("rev_0", "built again", 100)]).await.unwrap();
    store.append(&shop, vec![build_line("rev_new", "built", 101)]).await.unwrap();
    assert!(store.build_log(&shop, "rev_1", 0, 10).await.unwrap().is_empty(), "the oldest build is kept");
    assert_eq!(texts(&store.build_log(&shop, "rev_0", 0, 10).await.unwrap()), ["built", "built again"]);
    assert_eq!(texts(&store.build_log(&shop, "rev_new", 0, 10).await.unwrap()), ["built"]);
    let last = format!("rev_{}", KEPT_BUILDS - 1);
    assert_eq!(texts(&store.build_log(&shop, &last, 0, 10).await.unwrap()), ["built"]);
}

pub async fn takes_text_whatever_a_program_put_in_it(store: &impl LogStore) {
    let shop = project("prj_shop");
    let lines = vec![line("before", 1), line(crate::HOSTILE, 2), build_line("rev_1", crate::HOSTILE, 3)];
    store.append(&shop, lines).await.unwrap();
    let kept = store.tail(&shop, 10).await.unwrap();
    assert_eq!(texts(&kept), ["before", crate::HOSTILE_KEPT, crate::HOSTILE_KEPT], "and the lines beside it");
    assert_eq!(texts(&store.build_log(&shop, "rev_1", 0, 10).await.unwrap()), [crate::HOSTILE_KEPT]);
}

/// Keeps lines of several projects in calls of a thousand.
async fn in_batches(store: &impl LogStore, lines: impl Iterator<Item = (ProjectId, NewLogLine)>) {
    let lines: Vec<_> = lines.collect();
    for batch in lines.chunks(1_000) {
        store.append_projects(batch.to_vec()).await.unwrap();
    }
}

pub async fn keeps_the_lines_of_several_projects_at_once_in_the_order_sent(store: &impl LogStore) {
    let [a, b, c] = ["prj_a", "prj_b", "prj_c"].map(project);
    store.append(&b, vec![line("b0", 9)]).await.unwrap();
    let sent = [(&c, "c1", 5), (&a, "a1", 4), (&b, "b1", 3), (&a, "a2", 2), (&c, "c2", 1), (&a, "a3", 4)];
    let sent = sent.map(|(project, text, at)| (project.clone(), line(text, at)));
    store.append_projects(sent.to_vec()).await.unwrap();
    for (project, said) in [(&a, &["a1", "a2", "a3"][..]), (&b, &["b0", "b1"]), (&c, &["c1", "c2"])] {
        let kept = store.tail(project, 10).await.unwrap();
        assert_eq!(texts(&kept), said, "{project}");
        assert!(kept.windows(2).all(|pair| pair[0].seq < pair[1].seq), "{project}: {kept:?}");
    }
}

pub async fn drops_the_oldest_lines_of_each_project_by_itself(store: &impl LogStore) {
    let [loud, quiet, new] = ["prj_loud", "prj_quiet", "prj_new"].map(project);
    // The quiet one's are older than any the loud one keeps.
    store.append(&quiet, (0..3).map(|n| line(&format!("quiet {n}"), n)).collect()).await.unwrap();
    in_batches(store, (0..KEPT_LOG_LINES).map(|n| (loud.clone(), line(&format!("line {n}"), 1)))).await;
    let sent = [(&loud, "loud"), (&quiet, "quiet 3"), (&new, "new"), (&loud, "louder")];
    store.append_projects(sent.map(|(of, text)| (of.clone(), line(text, 2))).to_vec()).await.unwrap();
    let kept = store.after(&loud, 0, KEPT_LOG_LINES * 2).await.unwrap();
    assert_eq!((kept.len(), kept[0].text.as_str()), (KEPT_LOG_LINES, "line 2"));
    assert_eq!(texts(&kept[KEPT_LOG_LINES - 2..]), ["loud", "louder"]);
    let all = ["quiet 0", "quiet 1", "quiet 2", "quiet 3"];
    assert_eq!(texts(&store.tail(&quiet, 10).await.unwrap()), all);
    assert_eq!(texts(&store.tail(&new, 10).await.unwrap()), ["new"]);
}

pub async fn keeps_the_newest_lines_of_each_build_by_itself(store: &impl LogStore) {
    let [a, b] = ["prj_a", "prj_b"].map(project);
    // Of two builds of one project and one of another, two are full, and two have one name.
    let builds = [(&a, "rev_1", KEPT_BUILD_LINES), (&a, "rev_2", 3), (&b, "rev_1", KEPT_BUILD_LINES)];
    let before = builds.into_iter().rev().flat_map(|(project, revision, lines)| {
        (0..lines).map(move |n| (project.clone(), build_line(revision, &format!("line {n}"), 1)))
    });
    in_batches(store, before).await;
    let sent = [(&a, "rev_1"), (&b, "rev_1"), (&a, "rev_2"), (&a, "rev_1")];
    let sent = sent.map(|(project, revision)| (project.clone(), build_line(revision, "last", 2)));
    store.append_projects(sent.to_vec()).await.unwrap();
    for ((project, revision, _), (lines, first)) in
        builds.into_iter().zip([(KEPT_BUILD_LINES, "line 2"), (4, "line 0"), (KEPT_BUILD_LINES, "line 1")])
    {
        let kept = store.build_log(project, revision, 0, KEPT_BUILD_LINES * 2).await.unwrap();
        assert_eq!((kept.len(), kept[0].text.as_str()), (lines, first), "{revision} of {project}");
        assert_eq!(kept[lines - 1].text, "last", "{revision} of {project}");
    }
}

pub async fn keeps_the_builds_written_to_last_of_each_project(store: &impl LogStore) {
    let [a, b] = ["prj_a", "prj_b"].map(project);
    let built =
        |project: &ProjectId, n: usize| (project.clone(), build_line(&format!("rev_{n}"), "built", 1));
    // All of one project's are older than the other's.
    in_batches(store, [&b, &a].into_iter().flat_map(|of| (0..KEPT_BUILDS).map(move |n| built(of, n)))).await;
    let kept = async |project: &ProjectId| {
        let mut kept = Vec::new();
        for n in 0..KEPT_BUILDS + 2 {
            let lines = store.build_log(project, &format!("rev_{n}"), 0, 10).await.unwrap();
            kept.extend((!lines.is_empty()).then_some(n));
        }
        kept
    };
    // A new build of one, beside a line more of an old build of the other.
    store.append_projects(vec![built(&a, KEPT_BUILDS), built(&b, 0)]).await.unwrap();
    assert_eq!(kept(&a).await, Vec::from_iter(1..=KEPT_BUILDS));
    assert_eq!(kept(&b).await, Vec::from_iter(0..KEPT_BUILDS), "a build of another project took one");
    // One of each: each loses its own oldest, which of the second is not the first any more.
    store.append_projects(vec![built(&b, KEPT_BUILDS), built(&a, KEPT_BUILDS + 1)]).await.unwrap();
    assert_eq!(kept(&a).await, Vec::from_iter(2..KEPT_BUILDS + 2));
    assert_eq!(kept(&b).await, Vec::from_iter((0..=KEPT_BUILDS).filter(|n| *n != 1)));
}

#[macro_export]
macro_rules! log_store_contract {
    (async $make:expr, $run:path) => {
        mod log_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(log_store; async $make, $run; takes_text_whatever_a_program_put_in_it, keeps_lines_in_order_with_rising_numbers,
                gives_the_newest_lines_and_what_came_after_a_line, keeps_projects_apart,
                drops_the_oldest_lines_beyond_what_it_keeps, keeps_each_builds_output_with_its_revision,
                keeps_the_newest_lines_of_each_build, keeps_the_builds_written_to_last,
                keeps_the_lines_of_several_projects_at_once_in_the_order_sent,
                drops_the_oldest_lines_of_each_project_by_itself,
                keeps_the_newest_lines_of_each_build_by_itself,
                keeps_the_builds_written_to_last_of_each_project);
        }
    };
    ($make:expr) => {
        mod log_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(log_store; sync $make; takes_text_whatever_a_program_put_in_it, keeps_lines_in_order_with_rising_numbers,
                gives_the_newest_lines_and_what_came_after_a_line, keeps_projects_apart,
                drops_the_oldest_lines_beyond_what_it_keeps, keeps_each_builds_output_with_its_revision,
                keeps_the_newest_lines_of_each_build, keeps_the_builds_written_to_last,
                keeps_the_lines_of_several_projects_at_once_in_the_order_sent,
                drops_the_oldest_lines_of_each_project_by_itself,
                keeps_the_newest_lines_of_each_build_by_itself,
                keeps_the_builds_written_to_last_of_each_project);
        }
    };
}
