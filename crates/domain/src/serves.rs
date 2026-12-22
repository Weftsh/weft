//! What the router answers a deploy's visitors from: decided here alone, for the router, which serves it, and for what a
//! person is told the deploy runs (`Running`).
//!
//! A checkout is a repository's source, and beside it whatever its build left (an image's whole filesystem, say). It is
//! served only for a deploy that is nothing but files, or whose configuration names the project's own folder. What
//! runs something, or names a folder it does not have, serves nothing rather than the checkout.

use crate::deploy_spec::{ConfigKind, DeploySpec};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Serves<'a> {
    /// The files in this folder of the project's: names alone, joined by `/`. A deploy that runs a web process too has
    /// it answer whatever is not among them.
    Output(&'a str),
    /// The files of the project's own folder, but what `never_served` names.
    Checkout,
    /// The same, beside its functions in `api/` (decision 0135), whose source is never served.
    CheckoutWithFunctions,
    /// No files: its web process answers everything.
    App,
    /// Nothing: no one visits a deploy that runs only workers or crons (decision 0206).
    Nothing,
}

/// Where an output directory is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place<'a> {
    /// The project's own folder (`.`), which holds its source too.
    Project,
    /// The folder inside it with this path.
    Inside(&'a str),
    /// Anywhere else, or written in a way that is not read.
    Elsewhere,
}

fn place(directory: &str) -> Place<'_> {
    match directory.trim_end_matches('/') {
        "" if directory.starts_with('/') => Place::Elsewhere,
        "" | "." => Place::Project,
        folder if folder.split('/').any(|name| ["", ".", "..", ".git"].contains(&name)) => Place::Elsewhere,
        folder => Place::Inside(folder),
    }
}

impl DeploySpec {
    /// What visitors of this deploy are answered from.
    pub fn serves(&self) -> Serves<'_> {
        let no_files = if self.web().is_some() { Serves::App } else { Serves::Nothing };
        let names_the_project = match self.build.output_directory.as_deref().map(place) {
            Some(Place::Inside(folder)) => return Serves::Output(folder),
            Some(Place::Elsewhere) => return no_files,
            Some(Place::Project) => true,
            None => false,
        };
        // An image's checkout holds its filesystem, and a build output's only what its own folder does not.
        if self.build.dockerfile.is_some() || self.image.is_some() || self.output.is_some() {
            return no_files;
        }
        if self.api.is_some() {
            return Serves::CheckoutWithFunctions;
        }
        if self.web().is_some() {
            return Serves::App;
        }
        if names_the_project || self.is_only_files() { Serves::Checkout } else { Serves::Nothing }
    }

    /// Whether nothing says the project runs: no process, and no file that only says what to run.
    fn is_only_files(&self) -> bool {
        match self.source {
            ConfigKind::Procfile | ConfigKind::Dockerfile => false,
            ConfigKind::BuildOutput | ConfigKind::Platform | ConfigKind::Vercel | ConfigKind::Detected => {
                self.services.is_empty()
            }
        }
    }
}

#[cfg(test)]
#[path = "serves_tests.rs"]
mod tests;
