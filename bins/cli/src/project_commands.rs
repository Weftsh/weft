//! A project's variables, custom domains, bypass tokens, metrics and uptime: `weft env`, `weft domains`,
//! `weft bypass`, `weft metrics` and `weft uptime`.

use std::io::BufRead;
use std::path::Path;

use weft_contracts::{AddDomain, ApiError, CreateBypass, SetEnv};

use crate::client::{Client, segment};
use crate::{BypassCommand, DomainsCommand, Done, EnvCommand, link, read_value};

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
        EnvCommand::Set { project, key, value, environment, dry_run } => {
            let value = match value {
                Some(value) => value,
                None => read_value(input)?,
            };
            let path = format!("/v1/projects/{}/env/{}", segment(&project), segment(&key));
            client
                .put(&path, &SetEnv { value, environments: environment, dry_run })
                .map(|c| Done::EnvChanged(project, c))
        }
        EnvCommand::Unset { project, key, dry_run } => {
            let query = if dry_run { "?dry_run=true" } else { "" };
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
