//! `push-to-deploy.feature`: GitHub's webhook deliveries, signed as GitHub signs them, over real HTTP.

use cucumber::{then, when};
use weft_adapter_crypto::HmacSha256;
use weft_ports::MessageAuth;

use super::projects::weft;
use crate::world::{TOKEN, WEBHOOK_SECRET, Weft};

/// Sends a `push` delivery to the control plane, signed with `secret`.
async fn deliver(world: &mut Weft, payload: serde_json::Value, secret: &str) {
    deliver_event(world, "push", payload, secret).await;
}

/// Sends a delivery of `event` to the control plane, signed with `secret`, as GitHub sends it.
pub(super) async fn deliver_event(
    world: &mut Weft,
    event: &'static str,
    payload: serde_json::Value,
    secret: &str,
) {
    let url = format!("{}/v1/webhooks/github", world.api.clone().expect("the control plane is not running"));
    let body = payload.to_string();
    let tag = HmacSha256::new(secret).sign(body.as_bytes());
    let signature = format!("sha256={}", tag.iter().map(|b| format!("{b:02x}")).collect::<String>());
    let answer = tokio::task::spawn_blocking(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
        let mut response = agent
            .post(&url)
            .header("x-github-event", event)
            .header("x-hub-signature-256", &signature)
            .header("content-type", "application/json")
            .send(body.as_bytes())
            .unwrap();
        (response.status().as_u16(), response.body_mut().read_to_string().unwrap_or_default())
    })
    .await
    .unwrap();
    world.delivery = Some(answer);
}

fn push(reference: &str, commit: &str, repo: &str) -> serde_json::Value {
    serde_json::json!({ "ref": reference, "after": commit, "deleted": false, "repository": { "full_name": repo } })
}

#[when(regex = r#"^GitHub delivers a push of "([^"]+)" at commit "([^"]+)" to (\S+)$"#)]
async fn github_pushes(world: &mut Weft, branch: String, commit: String, repo: String) {
    // The pushed commit is in the repository the server fetches from, as it is on GitHub.
    if let Some(source) = &world.source {
        source.commit_as(&commit);
    }
    deliver(world, push(&format!("refs/heads/{branch}"), &commit, &repo), WEBHOOK_SECRET).await;
}

#[when(
    regex = r#"^GitHub delivers a push of "([^"]+)" at commit "([^"]+)" by "([^"]+)" saying "([^"]+)" to (\S+)$"#
)]
async fn github_pushes_a_commit_that_says(
    world: &mut Weft,
    branch: String,
    commit: String,
    author: String,
    message: String,
    repo: String,
) {
    let source = super::builds::repository(world);
    source.commit_as(&commit);
    source.note_newest(&message, &author);
    deliver(world, push(&format!("refs/heads/{branch}"), &commit, &repo), WEBHOOK_SECRET).await;
}

#[when(
    regex = r#"^GitHub delivers a push of "([^"]+)" at commit "([^"]+)" by GitHub user "([^"]+)" to (\S+), repository (\d+)$"#
)]
async fn github_pushes_with_its_ids(
    world: &mut Weft,
    branch: String,
    commit: String,
    login: String,
    repo: String,
    id: u64,
) {
    super::builds::repository(world).commit_as(&commit);
    let mut payload = push(&format!("refs/heads/{branch}"), &commit, &repo);
    // What GitHub says of the push and git does not (decision 0142).
    payload["repository"]["id"] = id.into();
    payload["head_commit"] = serde_json::json!({
        "id": commit,
        "message": "Pushed from the features harness",
        "author": { "username": login }
    });
    deliver(world, payload, WEBHOOK_SECRET).await;
}

#[when(regex = r#"^GitHub delivers a push of tag "([^"]+)" at commit "([^"]+)" to (\S+)$"#)]
async fn github_pushes_a_tag(world: &mut Weft, tag: String, commit: String, repo: String) {
    if let Some(source) = &world.source {
        source.commit_as(&commit);
    }
    deliver(world, push(&format!("refs/tags/{tag}"), &commit, &repo), WEBHOOK_SECRET).await;
}

#[when(regex = r#"^GitHub delivers the deletion of branch "([^"]+)" to (\S+)$"#)]
async fn github_deletes_a_branch(world: &mut Weft, branch: String, repo: String) {
    let mut payload =
        push(&format!("refs/heads/{branch}"), "0000000000000000000000000000000000000000", &repo);
    payload["deleted"] = serde_json::Value::Bool(true);
    deliver(world, payload, WEBHOOK_SECRET).await;
}

#[when(
    regex = r#"^someone delivers a push of "([^"]+)" at commit "([^"]+)" to (\S+) signed with another secret$"#
)]
async fn someone_forges_a_push(world: &mut Weft, branch: String, commit: String, repo: String) {
    deliver(world, push(&format!("refs/heads/{branch}"), &commit, &repo), "not the webhook secret").await;
}

#[then("GitHub's delivery is accepted")]
fn the_delivery_is_accepted(world: &mut Weft) {
    let (status, body) = world.delivery.clone().expect("nothing was delivered");
    assert_eq!(status, 202, "{body}");
}

#[then(regex = r"^the delivery is refused with status (\d+)$")]
fn the_delivery_is_refused(world: &mut Weft, status: u16) {
    let (answered, body) = world.delivery.clone().expect("nothing was delivered");
    assert_eq!(answered, status, "{body}");
}

#[then(regex = r#"^`weft deployments list (\S+)` shows "([^"]+)" building$"#)]
async fn the_list_shows_a_branch_building(world: &mut Weft, project: String, branch: String) {
    let outcome = weft(world, &format!("weft deployments list {project}"), TOKEN).await;
    let building = outcome.stdout.lines().any(|line| line.contains(&branch) && line.contains("building"));
    assert!(building, "no {branch} building in: {}", outcome.stdout);
}

#[then(regex = r"^(\S+) has (\d+) deployments?$")]
async fn the_project_has_deployments(world: &mut Weft, name: String, count: usize) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let team = super::github_app::team_of_project(world, &name).unwrap_or_else(weft_domain::TeamId::first);
    let project = state.projects().get(&team, &name).await.unwrap();
    let revisions = state.deployments().list(&project.id).await.unwrap().revisions;
    assert_eq!(revisions.len(), count, "GitHub's delivery was answered {:?}", world.delivery);
}

/// One look of the loop that every control plane runs every ten minutes.
#[when("the control plane looks for previews of deleted branches")]
async fn looks_for_deleted_branches(world: &mut Weft) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    weft_control_plane::deleted_branches::look(state).await;
}

#[then(regex = r"^(\S+) has (\d+) deployments?, (\d+) of them removed$")]
async fn deployments_removed(world: &mut Weft, name: String, count: usize, removed: usize) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let team = super::github_app::team_of_project(world, &name).unwrap_or_else(weft_domain::TeamId::first);
    let project = state.projects().get(&team, &name).await.unwrap();
    let revisions = state.deployments().list(&project.id).await.unwrap().revisions;
    let gone = revisions.iter().filter(|revision| revision.removed.is_some()).count();
    assert_eq!((revisions.len(), gone), (count, removed));
}
