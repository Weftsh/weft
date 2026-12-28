//! Heavy-suite scripts must not hardcode unscoped customer-app hosts
//! (`<project>.weft.localhost` / `<branch>--<project>.preview.weft.localhost`).
//! Free hosts are scoped (decision 0195); resolve them from Weft instead.

use std::path::{Path, PathBuf};

#[path = "tool_hosts_docs.rs"]
mod docs;

/// Files under `tools/` the check reads.
const ROOT: &str = "tools";

/// First labels that are not customer-app free hosts (control plane, platform zone, wildcards).
pub(crate) const ALLOWED_LABELS: &[&str] = &[
    "app", // control plane / dashboard host when used under weft.localhost in tests
    "www", // platform-zone record the e2e Route 53 stand-in keeps for the operator
];

/// Scans `tools/` for hardcoded unscoped customer-app hosts, and what tells people an app's address for the form
/// without a scope.
pub(crate) fn shape(root: &Path) -> Vec<String> {
    let mut problems = in_tools(root);
    problems.extend(docs::shape(root));
    problems
}

fn in_tools(root: &Path) -> Vec<String> {
    let dir = root.join(ROOT);
    let files = match collect_files(&dir) {
        Ok(files) => files,
        Err(error) => return vec![format!("{ROOT} cannot be read: {error}")],
    };
    let mut problems = Vec::new();
    for path in files {
        let rel = path.strip_prefix(root).unwrap_or(&path);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                problems.push(format!("{}: cannot read: {error}", rel.display()));
                continue;
            }
        };
        for (line_no, line) in text.lines().enumerate() {
            for host in unscoped_hosts_in(line) {
                problems.push(format!(
                    "{}:{}: hardcoded unscoped customer-app host `{host}` (decision 0195: resolve from `weft projects get` / deployments, or use a scoped `__HOST__` placeholder)",
                    rel.display(),
                    line_no + 1
                ));
            }
        }
    }
    problems
}

fn collect_files(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(here) = stack.pop() {
        for entry in std::fs::read_dir(&here)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name.starts_with('.') {
                continue;
            }
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            if matches!(ext, "sh" | "py" | "mjs" | "js" | "yaml" | "yml" | "tsv" | "md" | "json")
                || name.ends_with(".sh")
            {
                out.push(path);
            }
        }
    }
    out.sort();
    Ok(out)
}

/// Unscoped free hosts on a line: production `<slug>.weft.localhost` or preview
/// `<branch>--<slug>.preview.weft.localhost`, plus `$var.weft.localhost` shell forms that build the same.
fn unscoped_hosts_in(line: &str) -> Vec<String> {
    let mut found = Vec::new();
    // Shell: Host: $1.weft.localhost / $name.weft.localhost / ${name}.weft.localhost
    for (i, _) in line.match_indices(".weft.localhost") {
        let before = &line[..i];
        if let Some(host) = shell_unscoped(before) {
            found.push(format!("{host}.weft.localhost"));
        }
    }
    for (i, _) in line.match_indices(".preview.weft.localhost") {
        let before = &line[..i];
        if let Some(host) = preview_unscoped(before) {
            found.push(format!("{host}.preview.weft.localhost"));
        }
    }
    // Literal production: <label>.weft.localhost where label is not scoped and not allowed.
    let lower = line.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find(".weft.localhost") {
        let end = from + at;
        // Skip preview hosts (handled above): they end with .preview before .weft.localhost.
        if end >= ".preview".len() && lower[end - ".preview".len()..end] == *".preview" {
            from = end + ".weft.localhost".len();
            continue;
        }
        let label_start = lower[..end].rfind(|c: char| !label_char(c)).map_or(0, |i| i + 1);
        if label_start < end {
            // `$name.weft.localhost` is the shell form (flagged above); do not also flag `name`.
            let label = &lower[label_start..end];
            let shell_var =
                label_start.checked_sub(1).and_then(|i| lower.as_bytes().get(i).copied()) == Some(b'$');
            if !shell_var && is_unscoped_production(label) {
                found.push(format!("{label}.weft.localhost"));
            }
        }
        from = end + ".weft.localhost".len();
    }
    found.sort();
    found.dedup();
    found
}

fn shell_unscoped(before: &str) -> Option<&str> {
    // …$1 or …$name or …${name}
    let trimmed = before.trim_end_matches(['"', '\'']);
    if let Some(rest) = trimmed.strip_suffix('}') {
        let name = rest.rsplit_once("${")?.1;
        if is_ident(name) {
            return Some(&trimmed[trimmed.len() - (name.len() + 3)..]);
        }
        return None;
    }
    let dollar = trimmed.rfind('$')?;
    let name = &trimmed[dollar + 1..];
    if name.is_empty() || !is_ident(name) && !name.chars().all(|c| c.is_ascii_digit()) {
        // $1 is digits-only; allow that form too.
        if name.chars().all(|c| c.is_ascii_digit()) && !name.is_empty() {
            return Some(&trimmed[dollar..]);
        }
        return None;
    }
    Some(&trimmed[dollar..])
}

fn preview_unscoped(before: &str) -> Option<&str> {
    let label_start = before.rfind(|c: char| !label_char(c)).map_or(0, |i| i + 1);
    let label = before[label_start..].to_ascii_lowercase();
    if label.is_empty() || !label.contains("--") {
        return None;
    }
    let (branch, project) = label.split_once("--")?;
    if branch.is_empty() || project.is_empty() {
        return None;
    }
    // Scoped preview: project ends with -<8 alnum scope>.
    if split_scope(project).is_some() {
        return None;
    }
    // Placeholders like shop-<scope> are documentation, not a real host.
    if project.contains('<') {
        return None;
    }
    Some(&before[label_start..])
}

fn is_unscoped_production(label: &str) -> bool {
    if label.is_empty() || label.contains('<') || label.contains('*') {
        return false;
    }
    if label.starts_with('$') || label.starts_with('_') {
        // Placeholders (__SITE_HOST__) and shell vars handled elsewhere.
        return false;
    }
    if ALLOWED_LABELS.contains(&label) {
        return false;
    }
    // Scoped free host: last `-` segment is an 8-char scope.
    if split_scope(label).is_some() {
        return false;
    }
    // A project slug: starts with a letter, lowercase/digits/hyphens.
    let mut chars = label.chars();
    let Some(first) = chars.next() else { return false };
    first.is_ascii_lowercase()
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !label.ends_with('-')
        && !label.contains("--")
}

fn split_scope(label: &str) -> Option<(&str, &str)> {
    let (project, scope) = label.rsplit_once('-')?;
    if scope.len() == 8
        && scope.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && !project.is_empty()
    {
        Some((project, scope))
    } else {
        None
    }
}

fn label_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '<' || c == '>' || c == '*'
}

fn is_ident(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {
            chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        }
        _ => false,
    }
}

#[cfg(test)]
#[path = "tool_hosts_tests.rs"]
mod tests;
