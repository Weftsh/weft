//! Vercel's Related Projects in `private-networks.feature` (decision 0167): a project's `vercel.json` names another
//! project, and the variables the agent keeps for the build's app say where that project is reached.

use cucumber::{given, then};
use serde_json::Value;

use super::networked::calling_app;
use super::networks::revision;
use crate::world::Weft;

#[given(regex = r"^the repository (\S+) has a vercel.json whose relatedProjects names (\S+)$")]
fn names_related(world: &mut Weft, repo: String, related: String) {
    let name = repo.rsplit('/').next().unwrap_or(&repo).to_owned();
    let mut files = calling_app(&name);
    files.push(("vercel.json".to_owned(), format!(r#"{{"relatedProjects": ["{related}"]}}"#)));
    let repositories = world.repositories.as_ref().expect("the scenario's repositories are not set up");
    repositories.commit(&repo, &files);
}

#[then(
    regex = r#"^(\S+)'s (preview of \S+) was given VERCEL_RELATED_PROJECTS naming "([^"]+)" as (\S+)'s preview and "([^"]+)" as its production$"#
)]
async fn given_related(
    world: &mut Weft,
    project: String,
    side: String,
    preview: String,
    related: String,
    production: String,
) {
    let preview = super::hosts::scoped_host(world, &preview).await;
    let production = super::hosts::scoped_host(world, &production).await;
    let (id, revision) = revision(world, &project, &side).await;
    let data = world.agent_data.as_ref().expect("no server is connected").path();
    let kept = data.join("builds").join(id.as_str()).join(format!("{revision}.vercel.json"));
    let kept: Value =
        serde_json::from_slice(&std::fs::read(&kept).expect("the agent kept no variables")).unwrap();
    let said = kept["VERCEL_RELATED_PROJECTS"]
        .as_str()
        .unwrap_or_else(|| panic!("no VERCEL_RELATED_PROJECTS: {kept}"));
    let entries: Vec<Value> = serde_json::from_str(said).unwrap();
    let entry = entries.iter().find(|entry| entry["project"]["name"] == related.as_str());
    let entry = entry.unwrap_or_else(|| panic!("{related} is not among {said}"));
    assert_eq!(entry["preview"]["branch"], preview.as_str(), "{said}");
    assert_eq!(entry["production"]["alias"], production.as_str(), "{said}");
}
