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

#[macro_export]
macro_rules! log_store_contract {
    (async $make:expr, $run:path) => {
        mod log_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(log_store; async $make, $run; takes_text_whatever_a_program_put_in_it, keeps_lines_in_order_with_rising_numbers,
                gives_the_newest_lines_and_what_came_after_a_line, keeps_projects_apart,
                drops_the_oldest_lines_beyond_what_it_keeps, keeps_each_builds_output_with_its_revision,
                keeps_the_newest_lines_of_each_build, keeps_the_builds_written_to_last);
        }
    };
    ($make:expr) => {
        mod log_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(log_store; sync $make; takes_text_whatever_a_program_put_in_it, keeps_lines_in_order_with_rising_numbers,
                gives_the_newest_lines_and_what_came_after_a_line, keeps_projects_apart,
                drops_the_oldest_lines_beyond_what_it_keeps, keeps_each_builds_output_with_its_revision,
                keeps_the_newest_lines_of_each_build, keeps_the_builds_written_to_last);
        }
    };
}
