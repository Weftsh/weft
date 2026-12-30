//! Reading a project from Vercel to move it to Weft (decision 0015), over Vercel's REST API with the token
//! the person gave for this import. Calls run on tokio's blocking pool, since `ureq` blocks.

use std::time::Duration;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use weft_ports::{ImportError, ImportedProject, ImportedVariable, Importer, MOST_ANSWER, read_at_most};

const CALL_LIMIT: Duration = Duration::from_secs(20);

/// Where Vercel's API is, unless a client is made [`at`](VercelApi::at) another address.
pub const API: &str = "https://api.vercel.com";

/// The most domains Vercel answers at a time.
const PER_PAGE: usize = 100;
/// More pages than any project's domains have: a list that goes on past them is an answer Weft cannot read.
const MOST_PAGES: usize = 50;

/// Build settings Vercel's dashboard can set, by `vercel.json`'s names.
const SETTINGS: [&str; 5] = ["buildCommand", "installCommand", "outputDirectory", "devCommand", "framework"];

#[derive(Clone)]
pub struct VercelApi {
    /// `https://api.vercel.com`
    base: String,
    http: ureq::Agent,
}

impl std::fmt::Debug for VercelApi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VercelApi").field("base", &self.base).finish_non_exhaustive()
    }
}

impl Default for VercelApi {
    fn default() -> Self {
        Self::at(API)
    }
}

#[derive(Deserialize)]
struct Link {
    #[serde(rename = "type")]
    kind: Option<String>,
    org: Option<String>,
    repo: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Project {
    id: String,
    name: String,
    root_directory: Option<String>,
    link: Option<Link>,
    #[serde(flatten)]
    rest: serde_json::Map<String, serde_json::Value>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Targets {
    Many(Vec<String>),
    One(String),
}

#[derive(Deserialize)]
struct Env {
    key: String,
    value: Option<String>,
    target: Option<Targets>,
    #[serde(rename = "type")]
    kind: Option<String>,
}

#[derive(Deserialize)]
struct Envs {
    envs: Vec<Env>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Domain {
    name: String,
    git_branch: Option<String>,
}

#[derive(Deserialize)]
struct Domains {
    domains: Vec<Domain>,
    pagination: Option<Pagination>,
}

#[derive(Deserialize)]
struct Pagination {
    /// What the next page is asked for with, as `until`; none on the last.
    next: Option<u64>,
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => char::from(b).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Every domain of a project, each page asked of `read` by its query.
fn every_page(read: impl Fn(&str) -> Result<Domains, ImportError>) -> Result<Vec<Domain>, ImportError> {
    let mut all = Vec::new();
    let mut query = format!("limit={PER_PAGE}");
    for _ in 0..MOST_PAGES {
        let here = read(&query)?;
        all.extend(here.domains);
        let Some(next) = here.pagination.and_then(|p| p.next) else { return Ok(all) };
        query = format!("limit={PER_PAGE}&until={next}");
    }
    Err(ImportError::Unavailable(format!("Vercel's list of domains goes on past {MOST_PAGES} pages")))
}

impl VercelApi {
    /// Vercel's API at another address: a stand-in in tests.
    pub fn at(base: &str) -> Self {
        let http = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(CALL_LIMIT))
            // Its own host alone: a redirect is never followed (decision 0111).
            .max_redirects(0)
            // Each call on a connection of its own: Vercel may close one kept for the next just as that call is
            // written on it (#2234).
            .max_idle_connections(0)
            .user_agent("weft-import")
            .build()
            .into();
        Self { base: base.trim_end_matches('/').to_owned(), http }
    }

    fn get<T: DeserializeOwned>(&self, token: &str, path: &str, project: &str) -> Result<T, ImportError> {
        let mut response = self
            .http
            .get(format!("{}{path}", self.base))
            .header("authorization", format!("Bearer {token}"))
            .call()
            .map_err(|e| ImportError::Unavailable(e.to_string()))?;
        match response.status().as_u16() {
            200 => {
                let body = read_at_most(response.body_mut().as_reader(), MOST_ANSWER)
                    .map_err(|e| ImportError::Unavailable(e.to_string()))?;
                serde_json::from_slice(&body).map_err(|e| ImportError::Unavailable(e.to_string()))
            }
            401 | 403 => Err(ImportError::Refused(
                "Vercel did not accept the token for this project or team".to_owned(),
            )),
            404 => Err(ImportError::NotFound(project.to_owned())),
            status => Err(ImportError::Unavailable(format!("Vercel answered {status}"))),
        }
    }

    fn read_blocking(
        &self,
        token: &str,
        team: Option<&str>,
        name: &str,
    ) -> Result<ImportedProject, ImportError> {
        let scope = team.map(|t| format!("teamId={}", encode(t)));
        let query = |extra: &str| match (&scope, extra.is_empty()) {
            (Some(scope), true) => format!("?{scope}"),
            (Some(scope), false) => format!("?{extra}&{scope}"),
            (None, true) => String::new(),
            (None, false) => format!("?{extra}"),
        };
        let id = encode(name);
        let project: Project = self.get(token, &format!("/v9/projects/{id}{}", query("")), name)?;
        let envs: Envs =
            self.get(token, &format!("/v10/projects/{id}/env{}", query("decrypt=true")), name)?;
        let domains =
            every_page(|page| self.get(token, &format!("/v9/projects/{id}/domains{}", query(page)), name))?;
        let repo = project
            .link
            .as_ref()
            .filter(|l| l.kind.as_deref() == Some("github"))
            .and_then(|l| Some(format!("{}/{}", l.org.as_deref()?, l.repo.as_deref()?)));
        let settings = SETTINGS
            .iter()
            .filter_map(|key| {
                let value = project.rest.get(*key)?.as_str()?;
                (!value.is_empty()).then(|| ((*key).to_owned(), value.to_owned()))
            })
            .collect();
        let variables = envs
            .envs
            .into_iter()
            .filter(|env| env.kind.as_deref() != Some("system"))
            .map(|env| {
                let hidden = matches!(env.kind.as_deref(), Some("sensitive" | "secret"));
                ImportedVariable {
                    name: env.key,
                    value: env.value.filter(|_| !hidden),
                    targets: match env.target {
                        Some(Targets::Many(targets)) => targets,
                        Some(Targets::One(target)) => vec![target],
                        None => Vec::new(),
                    },
                }
            })
            .collect();
        let (branch, production): (Vec<Domain>, Vec<Domain>) =
            domains.into_iter().partition(|d| d.git_branch.is_some());
        Ok(ImportedProject {
            id: project.id,
            name: project.name,
            repo,
            root_directory: project.root_directory.filter(|r| !r.is_empty()),
            settings,
            variables,
            domains: production.into_iter().map(|d| d.name).collect(),
            branch_domains: branch.into_iter().map(|d| d.name).collect(),
        })
    }
}

impl Importer for VercelApi {
    async fn read(
        &self,
        token: &str,
        team: Option<&str>,
        project: &str,
    ) -> Result<ImportedProject, ImportError> {
        let (api, token, team, project) =
            (self.clone(), token.to_owned(), team.map(str::to_owned), project.to_owned());
        tokio::task::spawn_blocking(move || api.read_blocking(&token, team.as_deref(), &project))
            .await
            .map_err(|e| ImportError::Unavailable(e.to_string()))?
    }
}

#[cfg(test)]
mod closing_tests;
#[cfg(test)]
mod tests;
