//! `preview-removal.feature`: what a person and an agent see of a preview they removed (decision 0258).

use cucumber::{given, then};
use serde_json::Value;
use weft_ports::Clock;

use super::projects::weft;
use crate::world::{TOKEN, Weft};

#[given(regex = r#"^the repository (\S+) is an app whose build prints "([^"]+)"$"#)]
fn an_app_whose_build_prints(world: &mut Weft, _repo: String, text: String) {
    let build = format!("echo '{text}'");
    let platform =
        serde_json::json!({ "buildCommand": build, "processes": { "web": "python3 server.py" } }).to_string();
    let server = super::apps::app_answering("Hello from the app");
    let files = [("platform.json", platform.as_str()), ("server.py", server.as_str())];
    world.source.as_ref().expect("no server is connected").commit(&files);
}

/// Shop's deployments as the API gives them, newest first.
async fn listed(world: &Weft) -> Vec<Value> {
    let outcome = weft(world, "weft --json deployments list shop", TOKEN).await;
    serde_json::from_str(&outcome.stdout).unwrap_or_else(|e| panic!("{e}: {}", outcome.stdout))
}

#[then(
    regex = r#"^`weft deployments list shop` shows (\d+) deployments? removed by "([^"]+)", with no address$"#
)]
async fn shows_them_removed(world: &mut Weft, count: usize, by: String) {
    let printed = weft(world, "weft deployments list shop", TOKEN).await.stdout;
    let rows = printed.lines().filter(|line| line.trim_end().ends_with("  removed")).count();
    let says = printed.lines().filter(|line| line.trim() == format!("removed by {by}")).count();
    assert_eq!((rows, says), (count, count), "{printed}");
    assert!(!printed.contains("://"), "{printed}");
}

#[then(regex = r#"^the build log of each deployment of shop shows "([^"]+)"$"#)]
async fn each_build_log_shows(world: &mut Weft, text: String) {
    for deployment in listed(world).await {
        let id = deployment["id"].as_str().unwrap();
        let log = weft(world, &format!("weft deployments logs shop {id}"), TOKEN).await.stdout;
        assert!(log.contains(&text), "{id}: {log}");
    }
}

#[then(expr = "the API still gives the latest deployment of shop as {string}")]
async fn the_api_gives_its_status(world: &mut Weft, status: String) {
    let newest = listed(world).await.remove(0);
    assert_eq!(newest["status"], status.as_str(), "{newest}");
    assert!(newest["removed_at"].is_u64() && newest["url"].is_string(), "{newest}");
}

#[then(regex = r"^it says of deployments (\d+) and (\d+) that each stays for production$")]
async fn each_stays(world: &mut Weft, first: usize, second: usize) {
    let mut says = "Removed the preview of main: 2 deployments.".to_owned();
    for n in [first, second] {
        let id = super::deployments::nth(world, n).await;
        says.push_str(&format!("\n{id} stays for production, which serves it or can be rolled back to it."));
    }
    let last = world.last.as_ref().expect("no command ran");
    assert_eq!(last.stdout.trim_end(), says);
}

/// From what it was answered (`every answer succeeded`), by a clock that stood still since the deletion.
#[then("the agent reads that the latest deployment of shop goes 7 days after its branch was deleted")]
fn an_agent_reads_when_it_goes(world: &mut Weft) {
    let said = world.answers[0]["result"]["content"][0]["text"].as_str().expect("no answer in words");
    let listed: Value = serde_json::from_str(said).unwrap_or_else(|e| panic!("{e}: {said}"));
    let now = world.clock.as_ref().expect("the control plane is not running").now();
    let goes = now.plus(weft_domain::Removed::AFTER_ITS_BRANCH).as_millis();
    assert_eq!(listed[0]["goes_at"], goes, "{listed}");
}
