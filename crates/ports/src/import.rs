//! Reading a project from the host it lives on now, to move it to Weft (decision 0015). Vercel first; every
//! host is another adapter of the same port.

use std::future::Future;

/// One variable as the other host keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedVariable {
    pub name: String,
    /// `None` when the host will not show it (Vercel's sensitive variables).
    pub value: Option<String>,
    /// The host's own environments, lowercase: `production`, `preview`, `development`.
    pub targets: Vec<String>,
}

/// A project as the other host describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedProject {
    /// The host's own id for the project (Vercel's `prj_…`), by which a `vercel.json` written for it names the
    /// project among its related projects (decision 0167).
    pub id: String,
    pub name: String,
    /// `owner/name` on GitHub, when the project is linked to a repository there.
    pub repo: Option<String>,
    pub root_directory: Option<String>,
    /// Build settings made on the host's dashboard rather than in a file, by `vercel.json`'s key names:
    /// `buildCommand`, `installCommand`, `outputDirectory`, `devCommand`, `framework`.
    pub settings: Vec<(String, String)>,
    pub variables: Vec<ImportedVariable>,
    pub domains: Vec<String>,
    /// Domains the host serves one branch on, not production: named, not copied.
    pub branch_domains: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImportError {
    /// The token is wrong, expired, or cannot see that project or team.
    #[error("the host refused the token: {0}")]
    Refused(String),
    #[error("no project called {0} that this token can see")]
    NotFound(String),
    #[error("the host could not be reached: {0}")]
    Unavailable(String),
}

/// Reads one project with a token the person gave for this import alone.
///
/// - `read` returns the project's repository, root directory, dashboard build settings, variables and
///   domains. A wrong token is `Refused`; a project the token cannot see is `NotFound`.
/// - `team` names the host's team or scope the project is under, when it is not the token's own.
pub trait Importer: Send + Sync {
    fn read(
        &self,
        token: &str,
        team: Option<&str>,
        project: &str,
    ) -> impl Future<Output = Result<ImportedProject, ImportError>> + Send;
}

/// A shared importer: what the control plane and a test can both hold.
impl<T: Importer + ?Sized> Importer for std::sync::Arc<T> {
    fn read(
        &self,
        token: &str,
        team: Option<&str>,
        project: &str,
    ) -> impl Future<Output = Result<ImportedProject, ImportError>> + Send {
        (**self).read(token, team, project)
    }
}
