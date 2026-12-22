//! Maps scenario hosts written as `<project>.weft.test` to the scoped free hosts the platform
//! publishes (`<project>-<scope>.…`, decision 0195), so feature files stay readable.

use weft_domain::{
    BranchLabel, PreviewLabel, ProductionLabel, Project, ProjectSlug, preview_host, production_host,
    project_scope,
};
use weft_ports::ProjectStore;

use crate::world::Weft;

/// Rewrites an unscoped Weft host to the project's scoped free host. Custom domains and already-scoped
/// hosts are left alone. Without a control plane (or a matching project), returns `host` unchanged.
pub(crate) async fn scoped_host(world: &Weft, host: &str) -> String {
    let Some(state) = world.control_plane.as_ref() else {
        return host.to_owned();
    };
    let platform = state.domains.platform.as_str();
    let previews = state.domains.previews.as_str();
    if ProductionLabel::from_host(host, platform).is_some()
        || PreviewLabel::from_host(host, previews).is_some()
    {
        return host.to_owned();
    }
    let host_lower = host.trim_end_matches('.').to_ascii_lowercase();
    if let Some(label) = host_lower.strip_suffix(&format!(".{platform}"))
        && !label.contains('.')
        && !label.contains("--")
        && let Ok(slug) = ProjectSlug::parse(label)
        && let Some(project) = of_name(&*state.projects, &slug).await
    {
        return production_host(&project.name, &project_scope(&project.id), platform);
    }
    if let Some(label) = host_lower.strip_suffix(&format!(".{previews}"))
        && let Some((branch, project)) = label.split_once("--")
        && (!project.contains('-') || ProductionLabel::parse(project).is_none())
        && let (Some(branch), Ok(slug)) = (BranchLabel::parse_label(branch), ProjectSlug::parse(project))
        && let Some(found) = of_name(&*state.projects, &slug).await
    {
        return preview_host(&branch, &found.name, &project_scope(&found.id), previews);
    }
    host.to_owned()
}

/// The project of a name, as a feature file writes it: a scenario whose teams share a name writes the scoped host.
async fn of_name(projects: &impl ProjectStore, name: &ProjectSlug) -> Option<Project> {
    projects.all().await.ok()?.into_iter().find(|project| project.name == *name)
}

/// The host of `host_and_path`, rewritten, with the path kept.
pub(crate) async fn scoped_url(world: &Weft, host_and_path: &str) -> String {
    let (host, path) = host_and_path.split_once('/').map_or((host_and_path, None), |(h, p)| (h, Some(p)));
    let host = scoped_host(world, host).await;
    match path {
        Some(path) => format!("{host}/{path}"),
        None => host,
    }
}

/// Rewrites every free Weft host in `text` (CLI words, expected bodies, locations) to its scoped form.
/// Finds hosts by scanning for the platform and previews suffixes, then rewrites each via [`scoped_host`],
/// so a concurrent run that briefly cannot list every project still rewrites each host it can resolve.
pub(crate) async fn scoped_text(world: &Weft, text: &str) -> String {
    let Some(state) = world.control_plane.as_ref() else {
        return text.to_owned();
    };
    let platform = state.domains.platform.as_str();
    let previews = state.domains.previews.as_str();
    let mut hosts = hosts_in(text, platform);
    hosts.extend(hosts_in(text, previews));
    hosts.sort();
    hosts.dedup();
    hosts.sort_by_key(|host| std::cmp::Reverse(host.len()));
    let mut out = text.to_owned();
    for host in hosts {
        let scoped = scoped_host(world, &host).await;
        if host != scoped {
            out = out.replace(&host, &scoped);
        }
    }
    out
}

/// Hostnames in `text` that end with `.{domain}` (case-insensitive), longest-label form.
fn hosts_in(text: &str, domain: &str) -> Vec<String> {
    let needle = format!(".{}", domain.to_ascii_lowercase());
    let lower = text.to_ascii_lowercase();
    let mut hosts = Vec::new();
    let mut from = 0;
    while let Some(at) = lower[from..].find(&needle) {
        let end = from + at + needle.len();
        let before = &lower[..from + at];
        let start = before.rfind(|c: char| !hostname_char(c)).map_or(0, |i| i + 1);
        if start < end {
            // Keep the original casing from `text` for the replace key.
            hosts.push(text[start..end].to_owned());
        }
        from = end;
    }
    hosts
}

fn hostname_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '.'
}
