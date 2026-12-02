//! `import-vercel.feature`: `weft import vercel` against the real control plane, with Vercel in memory.

use cucumber::gherkin::Step;
use cucumber::{given, then, when};
use weft_ports::{ImportedProject, ImportedVariable};

use super::projects::weft;
use crate::world::{Outcome, TOKEN, Weft};

#[given(regex = r#"^Vercel has a project "([^"]+)" for the token "([^"]+)", linked to (\S+) in "([^"]+)"$"#)]
fn vercel_has_a_project(world: &mut Weft, name: String, token: String, repo: String, root: String) {
    let project = ImportedProject {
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

#[given(expr = "the Vercel project's dashboard sets its build command to {string}")]
fn vercel_build_command(world: &mut Weft, command: String) {
    change(world, |project| project.settings.push(("buildCommand".to_owned(), command)));
}

#[when(regex = r#"^I run `(weft import vercel [^`]+)` with the Vercel token "([^"]+)"$"#)]
async fn import_with_token(world: &mut Weft, command: String, token: String) {
    let argv: Vec<String> = command.split_whitespace().map(str::to_owned).collect();
    let api = world.api.clone();
    let outcome = tokio::task::spawn_blocking(move || {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let env = move |key: &str| match key {
            "WEFT_API_URL" => api.clone(),
            "WEFT_TOKEN" => Some(TOKEN.to_owned()),
            "VERCEL_TOKEN" => Some(token.clone()),
            _ => None,
        };
        let code = weft_cli::run(argv, env, &mut std::io::empty(), &mut out, &mut err);
        Outcome {
            code,
            stdout: String::from_utf8_lossy(&out).into(),
            stderr: String::from_utf8_lossy(&err).into(),
        }
    })
    .await
    .unwrap();
    world.history.push((command, outcome.clone()));
    world.last = Some(outcome);
}

#[then(regex = r#"^`(weft domains [^`]+)` does not show "([^"]+)"$"#)]
async fn domains_do_not_show(world: &mut Weft, command: String, text: String) {
    let outcome = weft(world, &command, TOKEN).await;
    assert!(outcome.code == 0 && !outcome.stdout.contains(&text), "{outcome:?}");
}
