//! The `LogStore` contract: `weft_testkit::log_store_contract!((store, guard))`.

use weft_domain::{ProjectId, Timestamp};
use weft_ports::{KEPT_LOG_LINES, LogLine, LogStore, NewLogLine};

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

#[macro_export]
macro_rules! log_store_contract {
    (async $make:expr, $run:path) => {
        mod log_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(log_store; async $make, $run; keeps_lines_in_order_with_rising_numbers,
                gives_the_newest_lines_and_what_came_after_a_line, keeps_projects_apart,
                drops_the_oldest_lines_beyond_what_it_keeps);
        }
    };
    ($make:expr) => {
        mod log_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(log_store; sync $make; keeps_lines_in_order_with_rising_numbers,
                gives_the_newest_lines_and_what_came_after_a_line, keeps_projects_apart,
                drops_the_oldest_lines_beyond_what_it_keeps);
        }
    };
}
