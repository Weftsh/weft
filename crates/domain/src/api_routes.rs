//! Where a request reaches a function in `api/` (decision 0135), in Vercel's order. A function with no dynamic segment
//! is part of the filesystem, as a file is: `api/hello.ts` at `/api/hello`, `api/index.ts` at `/api`. After the
//! deploy's own rewrites, `/api/hello.ts` is read as `/api/hello` (or, with `cleanUrls`, redirected there), then each
//! dynamic function's route is tried, most segments first: `api/users/[id].ts` at `/api/users/42`, with `id=42` added
//! to the query. Whatever else is under `/api` is not found: no file and no rewrite answers there once a project has
//! functions.

use fancy_regex::Regex;

use crate::api_functions::{ApiFunctions, dynamic};
use crate::canonical_path::{CanonicalPath, literal};

/// A function a path reaches, and what its route adds to the query (`id=42`), as Vercel's routes write it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiHit {
    pub name: String,
    pub query: Option<String>,
}

#[derive(Debug, Clone)]
struct Dynamic {
    pattern: Regex,
    name: String,
    params: Vec<String>,
}

/// A deploy's functions, compiled once.
#[derive(Debug, Clone)]
pub struct ApiRoutes {
    /// The functions with no dynamic segment, by path (`/api/hello`), each with its name.
    fixed: Vec<(CanonicalPath, String)>,
    dynamic: Vec<Dynamic>,
    extension: Option<Regex>,
    clean_urls: bool,
    rest_to_app: bool,
}

impl ApiRoutes {
    pub fn compile(api: &ApiFunctions, clean_urls: bool) -> Self {
        let fixed = api.functions.iter().map(|function| &function.name);
        let fixed = fixed.filter(|name| !name.split('/').any(|part| dynamic(part).is_some()));
        let fixed = fixed.map(|name| (CanonicalPath::of(name), name.clone())).collect();
        let dynamic =
            api.functions.iter().filter_map(|function| route(&function.file, &function.name, clean_urls));
        let extensions: Vec<String> =
            api.extensions.iter().map(|e| fancy_regex::escape(e).into_owned()).collect();
        let extension = (!extensions.is_empty())
            .then(|| Regex::new(&format!(r"^/api/(.+)\.(?:{})$", extensions.join("|"))).ok())
            .flatten();
        Self { fixed, dynamic: dynamic.collect(), extension, clean_urls, rest_to_app: api.rest_to_app }
    }

    /// Whether a path under `/api` no function takes goes to the app (Next.js's own API routes), not 404.
    pub const fn rest_to_app(&self) -> bool {
        self.rest_to_app
    }

    /// The function with no dynamic segment at `path`, as the filesystem has it: `/api/hello` (or `/api/hello/`), and
    /// an index at its folder (`/api`, `/api/`) or by its own name (`/api/index`).
    pub fn at(&self, path: &CanonicalPath) -> Option<ApiHit> {
        let wanted = path.as_str().strip_suffix('/').unwrap_or(path.as_str());
        let mut fixed = self.fixed.iter().map(|(at, name)| (at.as_str(), name));
        let own = fixed.clone().find(|(at, _)| *at == wanted);
        let found = own.or_else(|| fixed.find(|(at, _)| at.strip_suffix("/index") == Some(wanted)));
        found.map(|(_, name)| ApiHit { name: name.clone(), query: None })
    }

    /// The function `path` reaches once neither a file nor a rewrite has answered: `/api/hello.ts` read as
    /// `/api/hello`, then the dynamic functions' routes.
    pub fn routed(&self, path: &CanonicalPath) -> Option<ApiHit> {
        let extension = self.extension.as_ref().filter(|_| !self.clean_urls);
        let stripped = extension
            .and_then(|extension| extension.captures(path.as_str()).ok().flatten()?.get(1))
            .map(|name| CanonicalPath::of(&format!("/api/{}", path.as_written(name.range()))));
        if let Some(hit) = stripped.as_ref().and_then(|stripped| self.at(stripped)) {
            return Some(hit);
        }
        let path = stripped.as_ref().unwrap_or(path);
        self.dynamic.iter().find_map(|route| {
            let captures = route.pattern.captures(path.as_str()).ok().flatten()?;
            let written = |i| captures.get(i).map(|m| path.as_written(m.range())).unwrap_or_default();
            let values = (1..=route.params.len()).map(written);
            let query: Vec<String> =
                route.params.iter().zip(values).map(|(name, value)| format!("{name}={value}")).collect();
            Some(ApiHit { name: route.name.clone(), query: (!query.is_empty()).then(|| query.join("&")) })
        })
    }

    /// With `cleanUrls`, where `/api/hello.ts` and `/api/v1/index` are sent: `/api/hello` and `/api/v1`, with a slash
    /// at the end when `trailingSlash` asks for one.
    pub fn clean_redirect(&self, path: &CanonicalPath, trailing_slash: bool) -> Option<String> {
        let extension = self.extension.as_ref().filter(|_| self.clean_urls)?;
        let slash = if trailing_slash { "/" } else { "" };
        let bare = path.as_str().strip_suffix('/').unwrap_or(path.as_str());
        let without = extension
            .captures(bare)
            .ok()
            .flatten()
            .and_then(|c| c.get(1))
            .map(|m| format!("api/{}", m.as_str()));
        let index = without.as_deref().unwrap_or(bare.trim_start_matches('/'));
        if let Some(folder) =
            index.strip_suffix("/index").filter(|folder| folder == &"api" || folder.starts_with("api/"))
        {
            return Some(format!("/{folder}{slash}"));
        }
        without.map(|without| format!("/{without}{slash}"))
    }

    /// Whether nothing but a function answers `path`: everything under `/api` once a project has functions.
    pub fn reserved(path: &CanonicalPath) -> bool {
        path.as_str() == "/api" || path.as_str().starts_with("/api/")
    }
}

/// A dynamic function's route, as Vercel writes it (`createRouteFromPath`); `None` for a function with no dynamic
/// segment, which the filesystem finds.
fn route(file: &str, name: &str, clean_urls: bool) -> Option<Dynamic> {
    let parts: Vec<&str> = file.split('/').collect();
    if !parts.iter().any(|part| dynamic(part).is_some()) {
        return None;
    }
    let mut params = Vec::new();
    let mut source = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        if let Some(param) = dynamic(part) {
            params.push(param.to_owned());
            source.push("([^/]+)".to_owned());
        } else if i + 1 == parts.len() {
            let (stem, extension) = part.rsplit_once('.').map_or((*part, ""), |(stem, ext)| (stem, ext));
            let escaped = fancy_regex::escape(&literal(stem)).into_owned();
            let index = stem == "index";
            let mut names = vec![if index { "/".to_owned() } else { format!("{escaped}/") }];
            names.push(if index { format!("/{escaped}") } else { escaped });
            if !clean_urls {
                let with = fancy_regex::escape(&literal(&format!("{stem}.{extension}"))).into_owned();
                names.push(if index { format!("/{with}") } else { with });
            }
            source.push(format!("({}){}", names.join("|"), if index { "?" } else { "" }));
        } else {
            source.push(fancy_regex::escape(&literal(part)).into_owned());
        }
    }
    let last = source.pop().unwrap_or_default();
    let index =
        parts.last().is_some_and(|part| part.rsplit_once('.').map_or(*part, |(stem, _)| stem) == "index");
    let pattern = if index && dynamic(parts.last().unwrap_or(&"")).is_none() {
        format!("^/{}{last}$", source.join("/"))
    } else {
        source.push(last);
        format!("^/{}$", source.join("/"))
    };
    let pattern = Regex::new(&pattern).ok()?;
    Some(Dynamic { pattern, name: name.to_owned(), params })
}

/// The query a function is given: the request's own, with what a route adds in place of any parameter of the same
/// name.
pub fn merge_query(own: Option<&str>, added: Option<&str>) -> Option<String> {
    let Some(added) = added.filter(|added| !added.is_empty()) else { return own.map(str::to_owned) };
    let key = |pair: &str| pair.split_once('=').map_or(pair, |(key, _)| key).to_owned();
    let replaced: Vec<String> = added.split('&').map(key).collect();
    let kept =
        own.unwrap_or_default().split('&').filter(|pair| !pair.is_empty() && !replaced.contains(&key(pair)));
    Some(kept.chain(added.split('&')).collect::<Vec<_>>().join("&"))
}

#[cfg(test)]
#[path = "api_routes_tests.rs"]
mod tests;
