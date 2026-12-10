//! `import-vercel.feature`: `weft import vercel` against the real control plane, with Vercel in memory.

use cucumber::gherkin::Step;
use cucumber::{given, then, when};
use weft_ports::{ImportedProject, ImportedVariable};

use crate::world::{TOKEN, Weft};

#[given(regex = r#"^Vercel has a project "([^"]+)" for the token "([^"]+)", linked to (\S+) in "([^"]+)"$"#)]
fn vercel_has_a_project(world: &mut Weft, name: String, token: String, repo: String, root: String) {
    let project = ImportedProject {
        id: format!("prj_{name}"),
        name: name.clone(),
        repo: Some(repo),
        root_directory: Some(root),
        settings: Vec::new(),
        variables: Vec::new(),
        domains: Vec::new(),
        branch_domains: Vec::new(),
    };
    world.vercel.as_ref().expect("the control plane is not running").add(&token, project);
    world.vercel_project = Some((token, name));
}

fn change(world: &Weft, how: impl FnOnce(&mut ImportedProject)) {
    let (token, name) = world.vercel_project.clone().expect("no Vercel project yet");
    world.vercel.as_ref().unwrap().change(&token, &name, how);
}

#[given("the Vercel project has these variables:")]
fn vercel_variables(world: &mut Weft, step: &Step) {
    let table = step.table.as_ref().expect("this step needs a table");
    let variables: Vec<ImportedVariable> = table
        .rows
        .iter()
        .skip(1)
        .map(|row| ImportedVariable {
            name: row[0].clone(),
            value: Some(row[1].clone()).filter(|v| !v.is_empty()),
            targets: row[2].split(',').map(|t| t.trim().to_owned()).collect(),
        })
        .collect();
    change(world, |project| project.variables = variables);
}

#[given(expr = "the Vercel project has the domains {string}")]
fn vercel_domains(world: &mut Weft, domains: String) {
    let domains: Vec<String> = domains.split(',').map(|d| d.trim().to_owned()).collect();
    change(world, |project| project.domains = domains);
}

#[given(
    regex = r#"^the Vercel project's dashboard sets its (build command|output directory|framework) to "([^"]+)"$"#
)]
fn vercel_build_setting(world: &mut Weft, setting: String, value: String) {
    let key = match setting.as_str() {
        "build command" => "buildCommand",
        "output directory" => "outputDirectory",
        _ => "framework",
    };
    change(world, |project| project.settings.push((key.to_owned(), value)));
}

#[when(regex = r#"^I run `(weft import vercel [^`]+)` with the Vercel token "([^"]+)"$"#)]
async fn import_with_token(world: &mut Weft, command: String, token: String) {
    let outcome = super::projects::weft_with(world, &command, TOKEN, &[("VERCEL_TOKEN", &token)]).await;
    world.history.push((command, outcome.clone()));
    world.last = Some(outcome);
}

#[then(
    regex = r#"^(\S+) keeps its id on Vercel, "([^"]+)", which a vercel.json names it by among related projects$"#
)]
async fn keeps_its_vercel_id(world: &mut Weft, project: String, id: String) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let found = state.projects().get(&weft_domain::TeamId::first(), &project).await.unwrap();
    assert_eq!(found.imported_from.as_deref(), Some(id.as_str()));
}
