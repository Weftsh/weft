//! A project, its variables, custom domains, bypass tokens, metrics and uptime: `weft projects`, `weft env`,
//! `weft domains`, `weft bypass`, `weft metrics` and `weft uptime`.

use std::io::BufRead;
use std::path::Path;

use serde_json::json;
use weft_contracts::{
    AddDomain, ApiError, CopyEnv, CreateBypass, CreateProject, DeploymentView, ExportEnv, ProjectView,
    SetEnv, UpdateProject,
};

use crate::client::{Client, segment};
use crate::over_memory::{self, ListOf};
use crate::{BypassCommand, DomainsCommand, Done, EnvCommand, ProjectsCommand, done, link, read_value};

pub(crate) fn projects(client: &Client, command: ProjectsCommand) -> Result<Done, ApiError> {
    match command {
        ProjectsCommand::Create {
            name,
            repo,
            root_directory,
            production_branch,
            dockerfile_path,
            node_version,
        } => {
            let new = CreateProject {
                name,
                repo,
                root_directory,
                production_branch,
                dockerfile_path,
                node_version,
            };
            client.post("/v1/projects", &new).map(Done::Created)
        }
        ProjectsCommand::Update(args) => {
            let update = UpdateProject {
                root_directory: args.root_directory,
                production_branch: args.production_branch,
                freeze_previews: args.freeze_previews,
                freeze_production: args.freeze_production,
                memory_production: args.memory_production,
                memory_previews: args.memory_previews,
                install_command: args.install_command,
                build_command: args.build_command,
                output_directory: args.output_directory,
                dev_command: args.dev_command,
                dockerfile_path: args.dockerfile_path,
                node_version: args.node_version,
                branch_previews_enabled: args.branch_previews_enabled,
                auto_deploy: args.auto_deploy,
                worker_only: args.worker_only,
                uptime_alerts_enabled: args.uptime_alerts_enabled,
                uptime_recovery_alerts: args.uptime_recovery_alerts,
                downtime_alert_delay_seconds: args.downtime_alert_delay_seconds,
                pause_alerts_during_deploy: args.pause_alerts_during_deploy,
            };
            let name = args.name;
            let changed = done::Changed {
                next_deploy: update.root_directory.is_some()
                    || update.production_branch.is_some()
                    || update.memory_production.is_some()
                    || update.memory_previews.is_some()
                    || !update.build_changes().is_empty(),
                freeze: update.freeze_previews.is_some() || update.freeze_production.is_some(),
                branch_previews: update.branch_previews_enabled.is_some()
                    || update.auto_deploy.is_some()
                    || update.worker_only.is_some()
                    || update.uptime_alerts_enabled.is_some()
                    || update.uptime_recovery_alerts.is_some()
                    || update.downtime_alert_delay_seconds.is_some()
                    || update.pause_alerts_during_deploy.is_some(),
            };
            let updated = client.put(&format!("/v1/projects/{}", segment(&name)), &update);
            updated.map(|project| Done::Updated(project, changed))
        }
        ProjectsCommand::List => client.get("/v1/projects").map(Done::Projects),
        ProjectsCommand::Get { name } => {
            client.get(&format!("/v1/projects/{}", segment(&name))).map(Done::Project)
        }
        ProjectsCommand::Stop { name } => client
            .post(&format!("/v1/projects/{}/stop", segment(&name)), &json!({}))
            .map(|project| Done::Stop(project, done::Stop::Stopped)),
        ProjectsCommand::Start { name } => {
            let path = format!("/v1/projects/{}", segment(&name));
            // The start's own answer is the same whether or not it was stopped. Whoever may not read it is told by the
            // start why they may not start it either.
            let before = client.get::<ProjectView>(&path).ok();
            let ran = before.is_some_and(|project| project.stopped.is_none());
            let did = if ran { done::Stop::Ran } else { done::Stop::Started };
            client.post(&format!("{path}/start"), &json!({})).map(|project| Done::Stop(project, did))
        }
        ProjectsCommand::Delete { name } => {
            client.delete(&format!("/v1/projects/{}", segment(&name))).map(Done::ProjectDeleted)
        }
    }
}

pub(crate) fn domains(client: &Client, command: DomainsCommand) -> Result<Done, ApiError> {
    match command {
        DomainsCommand::Add { project, domain } => client
            .post(&format!("/v1/projects/{}/domains", segment(&project)), &AddDomain { domain })
            .map(|d| Done::DomainAdded(project, d)),
        DomainsCommand::List { project } => client
            .get(&format!("/v1/projects/{}/domains", segment(&project)))
            .map(|l| Done::Domains(project, l)),
        DomainsCommand::Remove { project, domain } => client
            .delete(&format!("/v1/projects/{}/domains/{}", segment(&project), segment(&domain)))
            .map(|r| Done::DomainRemoved(project, r)),
    }
}

pub(crate) fn env(
    client: &Client,
    command: EnvCommand,
    input: &mut dyn BufRead,
    folder: &Path,
) -> Result<Done, ApiError> {
    let named = |project: Option<String>| link::project_or_linked(project, folder);
    match command {
        EnvCommand::List { project } => {
            let project = named(project)?;
            client.get(&format!("/v1/projects/{}/env", segment(&project))).map(|l| Done::EnvList(project, l))
        }
        EnvCommand::Set { project, key, value, environment, only, dry_run, no_redeploy } => {
            crate::typed::name(&key)?;
            let value = match value {
                Some(typed) => typed.0,
                None => read_value(input)?,
            };
            let path = format!("/v1/projects/{}/env/{}", segment(&project), segment(&key));
            client
                .put(&path, &SetEnv { value, environments: environment, only, dry_run, no_redeploy })
                .map(|c| Done::EnvChanged(project, c))
        }
        EnvCommand::Unset { project, key, dry_run, no_redeploy } => {
            let query = match (dry_run, no_redeploy) {
                (false, false) => "",
                (true, false) => "?dry_run=true",
                (false, true) => "?no_redeploy=true",
                (true, true) => "?dry_run=true&no_redeploy=true",
            };
            client
                .delete(&format!("/v1/projects/{}/env/{}{query}", segment(&project), segment(&key)))
                .map(|c| Done::EnvChanged(project, c))
        }
        EnvCommand::Pull { project, environment } => {
            let project = named(project)?;
            client
                .get(&format!("/v1/projects/{}/env/values/{}", segment(&project), segment(&environment)))
                .map(|v| Done::EnvValues(project, v))
        }
        EnvCommand::CopyFrom { project, from, environment, keys, overwrite, dry_run, no_redeploy } => client
            .post(
                &format!("/v1/projects/{}/env/copy-from", segment(&project)),
                &CopyEnv { from, environment, keys, overwrite, dry_run, no_redeploy },
            )
            .map(|c| Done::EnvCopied(project, c)),
        EnvCommand::Export { project, environment } => client
            .post(&format!("/v1/projects/{}/env/export", segment(&project)), &ExportEnv { environment })
            .map(|exported| Done::EnvExported(project, exported)),
    }
}

pub(crate) fn bypass(client: &Client, command: BypassCommand) -> Result<Done, ApiError> {
    match command {
        BypassCommand::Create { project, scope } => client
            .post(&format!("/v1/projects/{}/bypass-tokens", segment(&project)), &CreateBypass { scope })
            .map(|created| Done::BypassCreated(project, created)),
        BypassCommand::List { project } => client
            .get(&format!("/v1/projects/{}/bypass-tokens", segment(&project)))
            .map(|list| Done::BypassList(project, list)),
        BypassCommand::Revoke { project, id } => client
            .delete(&format!("/v1/projects/{}/bypass-tokens/{}", segment(&project), segment(&id)))
            .map(|revoked| Done::BypassRevoked(project, revoked)),
    }
}

pub(crate) fn metrics(
    client: &Client,
    project: String,
    deployment: Option<&str>,
    minutes: u64,
) -> Result<Done, ApiError> {
    let only = deployment.map_or_else(String::new, |id| format!("&deployment={}", segment(id)));
    client
        .get(&format!("/v1/projects/{}/metrics?minutes={minutes}{only}", segment(&project)))
        .map(|view| Done::Metrics(project, minutes, view))
}

pub(crate) fn uptime(client: &Client, project: String) -> Result<Done, ApiError> {
    client
        .get(&format!("/v1/projects/{}/uptime", segment(&project)))
        .map(|view| Done::Uptime(project, crate::now_millis(), view))
}

pub(crate) fn deployments(client: &Client, project: String) -> Result<Done, ApiError> {
    let path = format!("/v1/projects/{}", segment(&project));
    let list: Vec<DeploymentView> = client.get(&format!("{path}/deployments"))?;
    let production_branch = match over_memory::any(&list) {
        true => Some(client.get::<ProjectView>(&path)?.production_branch),
        false => None,
    };
    Ok(Done::Deployments(ListOf { project, production_branch, now: crate::now_millis() }, list))
}

pub(crate) fn promote(client: &Client, project: String, deployment: &str) -> Result<Done, ApiError> {
    let path = format!("/v1/projects/{}/deployments/{}/promote", segment(&project), segment(deployment));
    client.post(&path, &json!({})).map(|d| Done::Live(project, d))
}

pub(crate) fn rollback(client: &Client, project: String) -> Result<Done, ApiError> {
    client
        .post(&format!("/v1/projects/{}/rollback", segment(&project)), &json!({}))
        .map(|d| Done::Live(project, d))
}

pub(crate) fn build_log(
    client: &Client,
    project: &str,
    deployment: String,
    lines: Option<usize>,
    after: Option<u64>,
) -> Result<Done, ApiError> {
    let query = [lines.map(|n| format!("lines={n}")), after.map(|seq| format!("after={seq}"))];
    let query = query.into_iter().flatten().collect::<Vec<_>>().join("&");
    let path = format!("/v1/projects/{}/deployments/{}/logs?{query}", segment(project), segment(&deployment));
    client.get(&path).map(|view| Done::BuildLog(deployment, view))
}
