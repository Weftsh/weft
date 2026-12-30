//! The turns a scenario has its server's agent take, as time passing would, until an app's processes are as many as
//! they should be: one that is taken out of service drains before it stops (decision 0035). And, when they never are,
//! what the agent and the router last said, so a machine that was slow can be told from an agent that stops nothing
//! (CI run 51640796714 could not say which it was).

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;
use weft_contracts::{RouterLoad, Upstreams};

use super::time_that_ran::Limit;
use crate::world::Weft;

/// How long the turns may take together, in time that ran: far past what they need on a busy machine, as the wait ends
/// with the turn that does it.
const WITHIN: Duration = super::https::ANSWERED_WITHIN;

/// Has the server's agent take turns until it runs `expected` processes of the project with id `project`.
pub(super) async fn until_it_runs(world: &Weft, project: &str, expected: usize) {
    let agent = world.agent.as_ref().expect("no server is connected");
    let data = world.agent_data.as_ref().expect("no server is connected").path();
    let turn = || {
        let agent = Arc::clone(agent);
        async move {
            match tokio::task::spawn_blocking(move || agent.run_once()).await {
                Ok(returned) => format!("{returned:?}"),
                Err(died) => format!("nothing: {died}"),
            }
        }
    };
    let took = take(turn, data, (project, expected), WITHIN).await;
    took.unwrap_or_else(|why| panic!("{why}"));
}

/// Takes `turn` again and again until `data` has the records of `expected` processes of `project`; past `within`, what
/// was seen of them instead.
async fn take<T: Future<Output = String>>(
    turn: impl Fn() -> T,
    data: &Path,
    (project, expected): (&str, usize),
    within: Duration,
) -> Result<(), String> {
    let limit = Limit::of(within);
    let mut last = "none was taken".to_owned();
    let mut turns = 0_u32;
    let mut published = Published::default();
    published.look(data, project);
    while processes_of(data, project).len() != expected {
        if limit.is_over() {
            return Err(format!(
                "after {turns} turns in {:.1} s the server runs {:?} of {project}, not {expected}; the last turn: {last}; {}",
                limit.ran().as_secs_f64(),
                processes_of(data, project),
                published.beside_the_report(data, project)
            ));
        }
        // Only told: how long the turn took. What ends it is the limit.
        // ast-grep-ignore: step-limit-counts-a-halt
        let began = Instant::now();
        // One that never ends fails the step too, saying so.
        last = match limit.wait_for(turn()).await {
            Ok(returned) => format!("{returned} after {:.1} s", began.elapsed().as_secs_f64()),
            Err(_) => format!("still under way after {:.1} s", began.elapsed().as_secs_f64()),
        };
        turns += 1;
        published.look(data, project);
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Ok(())
}

/// The processes the server runs of `project`, by the records the process runtime keeps until it has stopped them.
pub(super) fn processes_of(data: &Path, project: &str) -> Vec<String> {
    std::fs::read_dir(data.join("run"))
        .expect("the process runtime has no folder")
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.starts_with(&format!("{project}.")) && name.ends_with(".pid"))
        .collect()
}

/// Where the agent last told the router to send a project's requests, and the generation it was first seen to say so
/// in. A process taken from there is stopped once the router reports that generation and nothing in flight to it.
#[derive(Debug, Default)]
struct Published {
    addresses: Vec<String>,
    generation: u64,
}

impl Published {
    fn look(&mut self, data: &Path, project: &str) {
        let Ok(newest) = serde_json::from_slice::<Upstreams>(&read(data, "upstreams.json")) else { return };
        let of_it = newest.upstreams.into_iter().filter(|(key, _)| in_project(key, project));
        let addresses: Vec<String> = of_it.flat_map(|(_, addresses)| addresses).collect();
        if self.generation == 0 || addresses != self.addresses {
            *self = Self { addresses, generation: newest.generation };
        }
    }

    fn beside_the_report(&self, data: &Path, project: &str) -> String {
        let waits = format!(
            "the agent waits for the router to report generation {}, since which it sends {project} to {:?}",
            self.generation, self.addresses
        );
        let Ok(report) = serde_json::from_slice::<RouterLoad>(&read(data, "load.json")) else {
            return format!("{waits}; the router reported nothing");
        };
        let remembered: serde_json::Value =
            serde_json::from_slice(&read(data, "apps.json")).unwrap_or_default();
        let routed: Vec<&String> = report.routed.iter().filter(|key| in_project(key, project)).collect();
        format!(
            "{waits}; the router last reported generation {}, {:?} in flight, and {routed:?} still routed; how many it \
             runs comes of the replicas it remembers, {}, and the router's peaks, {:?}, and answers, {:?}",
            report.generation, report.in_flight, remembered["replicas"], report.peaks, report.answers
        )
    }
}

/// Whether `key` (`<project>/<revision>`) is of `project`.
fn in_project(key: &str, project: &str) -> bool {
    key.split_once('/').is_some_and(|(of, _)| of == project)
}

/// `file` as it is now: nothing before it is first written.
fn read(data: &Path, file: &str) -> Vec<u8> {
    std::fs::read(data.join(file)).unwrap_or_default()
}

#[cfg(test)]
#[path = "turns_tests.rs"]
mod tests;
