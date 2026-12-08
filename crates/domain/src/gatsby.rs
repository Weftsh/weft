//! Gatsby's routes as Vercel's builder plugin writes them, from what Gatsby knew as its build ended (decision 0147):
//! its trailing slash, its redirects (one with status 200 serves the page it names, as a rewrite), and then its 404
//! page for every miss outside `/api`: the one under its path prefix when it has one, where its files are.

use serde::{Deserialize, Serialize};

use crate::build_output::{OutputRoute, RouteEntry};
use crate::vercel_routes::{HighRedirect, HighRewrite, Transformed, transformed};

/// Where Weft's hook leaves what Gatsby knew, in the project's folder.
pub const GATSBY_ROUTING: &str = ".weft/gatsby.json";

/// What Gatsby's store held as its build ended, as Weft's hook writes it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatsbyRouting {
    /// gatsby-config's `trailingSlash`: `always`, `never`, `ignore` or `legacy`.
    #[serde(default)]
    pub trailing_slash: Option<String>,
    #[serde(default)]
    pub path_prefix: Option<String>,
    #[serde(default)]
    pub redirects: Vec<GatsbyRedirect>,
}

/// One of `createRedirect`'s.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatsbyRedirect {
    pub from_path: String,
    pub to_path: String,
    #[serde(default)]
    pub is_permanent: Option<bool>,
    #[serde(default)]
    pub status_code: Option<u16>,
}

impl GatsbyRouting {
    /// The routes, and the redirect Vercel's routing would refuse, which leaves out the redirects or rewrites from it on.
    pub fn routes(&self) -> Transformed {
        let trailing = match self.trailing_slash.as_deref() {
            Some("always") => Some(true),
            Some("never") => Some(false),
            _ => None,
        };
        let (mut redirects, mut rewrites) = (Vec::new(), Vec::new());
        for redirect in &self.redirects {
            let (source, destination) = (redirect.from_path.clone(), redirect.to_path.clone());
            if redirect.status_code == Some(200) {
                rewrites.push(HighRewrite { source, destination });
            } else {
                redirects.push(HighRedirect {
                    source,
                    destination,
                    permanent: redirect.is_permanent,
                    status: None,
                });
            }
        }
        let mut out = transformed(trailing, &redirects, &rewrites);
        out.routes.push(OutputRoute::Phase("error".to_owned()));
        let prefix = self.path_prefix.as_deref().unwrap_or_default().trim_end_matches('/');
        let pages = [(!prefix.is_empty()).then(|| format!("{prefix}/404.html")), Some("404.html".to_owned())];
        for dest in pages.into_iter().flatten() {
            let page = RouteEntry {
                src: "^(?!/api).*$".to_owned(),
                dest: Some(dest),
                status: Some(404),
                ..RouteEntry::default()
            };
            out.routes.push(OutputRoute::Route(page));
        }
        out
    }
}

#[cfg(test)]
#[path = "gatsby_tests.rs"]
mod tests;
