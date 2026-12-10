//! Another host's projects, in memory: a test puts a project there for a token, and imports it.

use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_ports::{ImportError, ImportedProject, Importer};

use crate::lock;

#[derive(Debug, Default)]
pub struct FakeHost {
    /// By token, then by project name.
    projects: Mutex<BTreeMap<String, BTreeMap<String, ImportedProject>>>,
}

impl FakeHost {
    /// Makes `project` readable with `token`, replacing one of the same name.
    pub fn add(&self, token: &str, project: ImportedProject) {
        lock(&self.projects).entry(token.to_owned()).or_default().insert(project.name.clone(), project);
    }

    /// Changes a project already there.
    pub fn change(&self, token: &str, name: &str, change: impl FnOnce(&mut ImportedProject)) {
        if let Some(project) = lock(&self.projects).get_mut(token).and_then(|p| p.get_mut(name)) {
            change(project);
        }
    }
}

impl Importer for FakeHost {
    async fn read(
        &self,
        token: &str,
        _team: Option<&str>,
        project: &str,
    ) -> Result<ImportedProject, ImportError> {
        let projects = lock(&self.projects);
        let mine =
            projects.get(token).ok_or_else(|| ImportError::Refused("the token is not valid".to_owned()))?;
        mine.get(project).cloned().ok_or_else(|| ImportError::NotFound(project.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use weft_ports::ImportedVariable;

    use super::*;

    fn variable(name: &str, value: Option<&str>, targets: &[&str]) -> ImportedVariable {
        ImportedVariable {
            name: name.to_owned(),
            value: value.map(str::to_owned),
            targets: targets.iter().map(|t| (*t).to_owned()).collect(),
        }
    }

    async fn make() -> (FakeHost, ()) {
        let host = FakeHost::default();
        host.add(
            "vercel-token",
            ImportedProject {
                id: "prj_abc".to_owned(),
                name: "storefront".to_owned(),
                repo: Some("acme/storefront".to_owned()),
                root_directory: Some("apps/web".to_owned()),
                settings: Vec::new(),
                variables: vec![
                    variable("DATABASE_URL", Some("postgres://db.internal/shop"), &["production"]),
                    variable("API_URL", Some("https://staging.example.com"), &["preview", "development"]),
                    variable("STRIPE_KEY", None, &["production", "preview"]),
                ],
                domains: vec!["storefront.com".to_owned(), "storefront.vercel.app".to_owned()],
                branch_domains: Vec::new(),
            },
        );
        (host, ())
    }

    fn run<F: std::future::Future>(future: F) -> F::Output {
        weft_testkit::block_on(future)
    }

    weft_testkit::importer_contract!(async make(), run);
}
