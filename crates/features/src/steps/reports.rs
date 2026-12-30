//! `abuse-takedown.feature`'s reports and reputation check (decision 0089): someone with no account reporting an app
//! at the real control plane's `/report`, as a program sends it, and the check asking a Web Risk in memory.

use cucumber::{given, then, when};
use weft_domain::reputation::Threat;

use super::https::ANSWERED_WITHIN;
use super::time_that_ran::answered;
use crate::world::Weft;

/// A report as a program sends it to `/report`: what the control plane answered, and its words.
#[given(regex = r#"^someone reported "([^"]+)" as (\w+), saying "([^"]+)"$"#)]
#[when(regex = r#"^someone reports "([^"]+)" as (\w+), saying "([^"]+)"$"#)]
async fn someone_reports(world: &mut Weft, address: String, reason: String, details: String) {
    let address = super::hosts::scoped_text(world, &address).await;
    let url = format!("{}/report", world.api.clone().expect("the control plane is not running"));
    let body = serde_json::json!({ "address": address, "reason": reason, "details": details }).to_string();
    let answer = tokio::task::spawn_blocking(move || {
        let sent = answered(ANSWERED_WITHIN, move || {
            let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
            let mut sent = agent.post(&url).header("content-type", "application/json").send(&body)?;
            Ok((sent.status().as_u16(), sent.body_mut().read_to_string().unwrap_or_default()))
        });
        sent.expect("the report was not answered")
    })
    .await
    .unwrap();
    world.report_answer = Some(answer);
}

fn report_answer(world: &Weft) -> (u16, String) {
    world.report_answer.clone().expect("nobody sent a report")
}

#[then("the report is taken")]
fn the_report_is_taken(world: &mut Weft) {
    let (status, body) = report_answer(world);
    assert_eq!(status, 201, "{body}");
}

#[then(regex = r#"^the report is refused, saying "([^"]+)"$"#)]
fn the_report_is_refused(world: &mut Weft, text: String) {
    let (status, body) = report_answer(world);
    assert_eq!(status, 400, "{body}");
    assert!(body.contains(&text), "{body}");
}

#[given(regex = r#"^Web Risk lists "([^"]+)" as social engineering$"#)]
async fn web_risk_lists(world: &mut Weft, url: String) {
    let url = super::hosts::scoped_text(world, &url).await;
    world
        .reputation
        .as_ref()
        .expect("the control plane has no reputation check")
        .list(&url, &[Threat::SocialEngineering]);
}

/// One pass of the check, as the control plane's loop makes each minute, remembering what it asked about when.
#[given("the reputation check ran")]
#[when("the reputation check runs")]
async fn the_reputation_check_runs(world: &mut Weft) {
    let state = world.control_plane.clone().expect("the control plane is not running");
    let mut checked = std::mem::take(&mut world.reputation_checked);
    weft_control_plane::reputation::pass(&state, &mut checked).await.unwrap();
    world.reputation_checked = checked;
}
