//! The pnpm workspace held to architecture.json (decision 0127), as the crates are held to it through cargo metadata:
//! each package in `web/pnpm-workspace.yaml` has an entry under `packages`, depends on no workspace package its entry
//! does not name, imports nothing its package.json does not declare (Node's own `node:` modules aside), and reaches no
//! file outside its folder but those its entry `reads`. And the root's package.json, which is no package: it pins pnpm
//! for whoever starts it there, at the version `web/package.json` names, and holds nothing else. Read without Node or
//! pnpm, so it runs in the pre-commit hook.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use crate::scan::strip_all_ts_comments;

/// A web package as architecture.json declares it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Declared {
    pub(crate) name: String,
    /// Its folder, from the repo's root.
    pub(crate) path: String,
    /// The workspace packages it may depend on.
    pub(crate) may_use: BTreeSet<String>,
    /// Folders and files outside its own it may import, from the repo's root.
    pub(crate) reads: Vec<String>,
}

/// A package's package.json, as far as the check reads it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Manifest {
    pub(crate) name: String,
    /// Every package it depends on, of any kind, with its version (`workspace:*` for one of the workspace's).
    pub(crate) depends_on: BTreeMap<String, String>,
}

const CODE: [&str; 9] = [".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs", ".astro"];
/// What a package manager writes where it installs: `web/` alone is a workspace, with the only lockfile.
const INSTALLED: [&str; 4] = ["pnpm-lock.yaml", "pnpm-workspace.yaml", "package-lock.json", "yarn.lock"];
/// What stands before the name of a module.
const KEYWORDS: [&str; 3] = ["from", "import", "require"];
const GENERATED: [&str; 4] = ["/node_modules/", "/.next/", "/out/", "/dist/"];

pub(crate) fn violations(root: &Path, files: &[String]) -> Vec<String> {
    let mut found = installed_at_the_root(files);
    found.extend(root_manifest(
        std::fs::read_to_string(root.join("package.json")).ok().as_deref(),
        &std::fs::read_to_string(root.join("web/package.json")).unwrap_or_default(),
    ));
    let declared = match declared(root) {
        Ok(declared) => declared,
        Err(problem) => {
            found.push(problem);
            return found;
        }
    };
    let listed =
        workspace(&std::fs::read_to_string(root.join("web/pnpm-workspace.yaml")).unwrap_or_default());
    found.extend(membership(&declared, &listed));
    for package in &declared {
        let manifest = match manifest(root, &package.path) {
            Ok(manifest) => manifest,
            Err(problem) => {
                found.push(problem);
                continue;
            }
        };
        found.extend(dependencies(package, &manifest, &declared));
        let prefix = format!("{}/", package.path);
        for file in files.iter().filter(|f| f.starts_with(&prefix) && is_code(f)) {
            let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
            found.extend(imports(package, &manifest, file, &text));
        }
    }
    found
}

/// The root's package.json, held to `web`, the text of `web/package.json`: corepack takes pnpm's version from the
/// nearest one with a `packageManager`, and its own default where there is none, which pnpm then refuses to run as.
pub(crate) fn root_manifest(root: Option<&str>, web: &str) -> Vec<String> {
    let pinned = serde_json::from_str::<Value>(web)
        .ok()
        .and_then(|json| json.get("packageManager").and_then(Value::as_str).map(str::to_owned));
    let Some(pinned) = pinned else {
        return vec!["web/package.json names no `packageManager`: it pins pnpm's version".to_owned()];
    };
    let whole = format!(r#"{{ "private": true, "packageManager": "{pinned}" }}"#);
    let Some(text) = root else {
        return vec![format!(
            "package.json is missing at the root, where pnpm is started too: write {whole}"
        )];
    };
    let fields = match serde_json::from_str::<serde_json::Map<String, Value>>(text) {
        Ok(fields) => fields,
        Err(error) => return vec![format!("package.json: {error}: write {whole}")],
    };
    let mut found = Vec::new();
    for (name, right) in [("private", Value::Bool(true)), ("packageManager", Value::String(pinned))] {
        match fields.get(name) {
            Some(is) if *is == right => {}
            Some(is) => found.push(format!(
                "package.json:{}: change `\"{name}\": {is}` to `\"{name}\": {right}`, as web/package.json has it",
                line_of(text, name)
            )),
            None => found.push(format!("package.json: add `\"{name}\": {right}`, as web/package.json has it")),
        }
    }
    found.extend(fields.keys().filter(|name| !["private", "packageManager"].contains(&name.as_str())).map(
        |name| {
            format!(
                "package.json:{}: take out `{name}`: the root's holds `private` and `packageManager` alone, and \
                 everything else is web/package.json's or a package's under web/",
                line_of(text, name)
            )
        },
    ));
    found
}

/// The line that gives the field `name`, counted from 1.
fn line_of(text: &str, name: &str) -> usize {
    let key = format!("\"{name}\"");
    let gives = |line: &str| line.split(&key).skip(1).any(|after| after.trim_start().starts_with(':'));
    text.lines().position(gives).map_or(1, |at| at + 1)
}

/// What an install at the root by mistake left there for the next commit.
pub(crate) fn installed_at_the_root(files: &[String]) -> Vec<String> {
    files
        .iter()
        .filter(|file| INSTALLED.contains(&file.as_str()))
        .map(|file| {
            format!("{file}: remove it: web/ is the workspace, so install there (`pnpm --dir web install`)")
        })
        .collect()
}

/// The `packages` section of architecture.json.
fn declared(root: &Path) -> Result<Vec<Declared>, String> {
    let text = std::fs::read_to_string(root.join("architecture.json"))
        .map_err(|e| format!("architecture.json: {e}"))?;
    let json: Value = serde_json::from_str(&text).map_err(|e| format!("architecture.json: {e}"))?;
    parse_declared(&json)
}

pub(crate) fn parse_declared(json: &Value) -> Result<Vec<Declared>, String> {
    let packages = json
        .get("packages")
        .and_then(Value::as_object)
        .ok_or("architecture.json: `packages` must list the web packages (decision 0127)")?;
    let mut declared = Vec::new();
    for (name, entry) in packages.iter().filter(|(name, _)| !name.starts_with('$')) {
        let path = entry
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("architecture.json: package {name} needs a `path`"))?;
        let strings = |key: &str| -> Vec<String> {
            entry
                .get(key)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        };
        declared.push(Declared {
            name: name.clone(),
            path: path.trim_end_matches('/').to_owned(),
            may_use: strings("mayUse").into_iter().collect(),
            reads: strings("reads"),
        });
    }
    Ok(declared)
}

/// The folders `web/pnpm-workspace.yaml` lists, from the repo's root.
pub(crate) fn workspace(yaml: &str) -> BTreeSet<String> {
    yaml.lines()
        .filter_map(|line| line.trim().strip_prefix("- "))
        .map(|item| format!("web/{}", item.trim().trim_matches(['"', '\'']).trim_end_matches('/')))
        .collect()
}

/// Every package the workspace lists has an entry, and every entry is a package it lists.
pub(crate) fn membership(declared: &[Declared], listed: &BTreeSet<String>) -> Vec<String> {
    let paths: BTreeSet<&str> = declared.iter().map(|d| d.path.as_str()).collect();
    let mut found: Vec<String> = listed
        .iter()
        .filter(|path| !paths.contains(path.as_str()))
        .map(|path| format!("{path} is in web/pnpm-workspace.yaml but not under `packages` in architecture.json: give it an entry (decision 0127)"))
        .collect();
    found.extend(declared.iter().filter(|d| !listed.contains(&d.path)).map(|d| {
        format!(
            "architecture.json declares {} at {}, which web/pnpm-workspace.yaml does not list",
            d.name, d.path
        )
    }));
    found
}

fn manifest(root: &Path, path: &str) -> Result<Manifest, String> {
    let file = format!("{path}/package.json");
    let text = std::fs::read_to_string(root.join(&file)).map_err(|e| format!("{file}: {e}"))?;
    let json: Value = serde_json::from_str(&text).map_err(|e| format!("{file}: {e}"))?;
    Ok(parse_manifest(&json))
}

pub(crate) fn parse_manifest(json: &Value) -> Manifest {
    let mut depends_on = BTreeMap::new();
    for kind in ["dependencies", "devDependencies", "peerDependencies", "optionalDependencies"] {
        for (name, version) in json.get(kind).and_then(Value::as_object).into_iter().flatten() {
            // ast-grep-ignore: json-as-unwrap-or — package.json ranges may be objects; empty string is fine for the graph
            depends_on.insert(name.clone(), version.as_str().unwrap_or_default().to_owned());
        }
    }
    // ast-grep-ignore: json-as-unwrap-or — package.json name is required by npm, empty only for broken manifests
    Manifest { name: json.get("name").and_then(Value::as_str).unwrap_or_default().to_owned(), depends_on }
}

/// The package's name is its entry's, and it depends on no workspace package its entry does not name.
pub(crate) fn dependencies(package: &Declared, manifest: &Manifest, declared: &[Declared]) -> Vec<String> {
    let mut found = Vec::new();
    if manifest.name != package.name {
        found.push(format!(
            "{}/package.json is named {:?}; architecture.json calls it {}",
            package.path, manifest.name, package.name
        ));
    }
    let ours: BTreeSet<&str> = declared.iter().map(|d| d.name.as_str()).collect();
    for (name, version) in &manifest.depends_on {
        let in_workspace = version.starts_with("workspace:") || ours.contains(name.as_str());
        if in_workspace && !package.may_use.contains(name) {
            found.push(format!(
                "{} depends on {name}, which its entry in architecture.json does not allow (`mayUse`): a new dependency between web packages is a change to that file (decision 0127)",
                package.name
            ));
        }
    }
    found
}

/// Each import in one of the package's files: of a workspace package its entry allows, of a package its package.json
/// declares, of Node's own, or of a file inside its folder or one it `reads`.
pub(crate) fn imports(package: &Declared, manifest: &Manifest, file: &str, text: &str) -> Vec<String> {
    let refusals = |text: &str| -> Vec<String> {
        let line_start =
            |(at, _)| text.get(..at).and_then(|ahead| ahead.rfind('\n')).map_or(0, |end| end + 1);
        let lines: BTreeSet<usize> =
            KEYWORDS.iter().flat_map(|keyword| text.match_indices(keyword)).map(line_start).collect();
        let named = lines
            .into_iter()
            .filter_map(|at| text.split_at_checked(at))
            .flat_map(|(ahead, from)| specifiers(from).into_iter().map(move |specifier| (ahead, specifier)));
        named
            .filter_map(|(ahead, specifier)| {
                let why = refused(package, manifest, file, &specifier)?;
                let number = ahead.matches('\n').count() + 1;
                Some(format!("{file}:{number}: imports {specifier:?}: {why} (decision 0127)"))
            })
            .collect()
    };
    let found = refusals(text);
    // Few files name one that is refused, in a comment or not, so few have their comments read out.
    if found.is_empty() { found } else { refusals(&strip_all_ts_comments(text)) }
}

fn refused(package: &Declared, manifest: &Manifest, file: &str, specifier: &str) -> Option<String> {
    let specifier = specifier.split('?').next().unwrap_or(specifier);
    if specifier.starts_with("node:") || specifier.starts_with("astro:") || specifier.starts_with("virtual:")
    {
        return None;
    }
    if specifier.starts_with('.') {
        let from = Path::new(file).parent().unwrap_or(Path::new(""));
        let Some(target) = normal(&from.join(specifier)) else {
            return Some("it climbs out of the repository".to_owned());
        };
        let inside = target.starts_with(&package.path)
            || package
                .reads
                .iter()
                .any(|read| target == read.trim_end_matches('/') || target.starts_with(read.as_str()));
        return (!inside).then(|| {
            format!("{target} is outside {}: import it as a package, or name it under `reads` in architecture.json", package.path)
        });
    }
    let name = package_name(specifier);
    // A package may import itself by its own name, through its package.json's exports.
    if name == package.name {
        return None;
    }
    if name.starts_with("@weft/") && !package.may_use.contains(&name) {
        return Some(format!("{} may not use {name} (`mayUse` in architecture.json)", package.name));
    }
    (!manifest.depends_on.contains_key(&name)).then(|| {
        format!("{name} is not in {}/package.json: declare it, so the lockfile pins it", package.path)
    })
}

/// `react`, `next` for `next/link`, `@weft/ui` for `@weft/ui/styles.css`.
fn package_name(specifier: &str) -> String {
    let mut parts = specifier.split('/');
    let first = parts.next().unwrap_or_default();
    match (first.starts_with('@'), parts.next()) {
        (true, Some(second)) => format!("{first}/{second}"),
        _ => first.to_owned(),
    }
}

/// The path with `.` and `..` taken out, from the repo's root; None when it climbs above it.
pub(crate) fn normal(path: &Path) -> Option<String> {
    let mut parts: Vec<&std::ffi::OsStr> = Vec::new();
    for component in path.components() {
        match component {
            Component::ParentDir => {
                parts.pop()?;
            }
            Component::Normal(part) => parts.push(part),
            _ => {}
        }
    }
    Some(parts.iter().collect::<PathBuf>().to_string_lossy().into_owned())
}

/// The module specifiers the first line of `text` names: `from "x"` and `import "x"` on a line that is an import or
/// export statement (or the `} from "x"` that ends one), and `import("x")` or `require("x")` anywhere. The string itself
/// may stand on a later line. A sentence in a string that says `from "/"` is no import.
pub(crate) fn specifiers(text: &str) -> Vec<String> {
    let line = text.lines().next().unwrap_or_default();
    let code = past_comments(line);
    if code.starts_with('*') {
        return Vec::new();
    }
    let statement = code.starts_with("import") || code.starts_with("export") || code.starts_with('}');
    let start = line.len() - code.len();
    let mut found = Vec::new();
    for keyword in KEYWORDS {
        for (at, _) in code.match_indices(keyword) {
            let of_a_name = |c: char| c.is_alphanumeric() || c == '_' || c == '.' || c == '$';
            if code.get(..at).is_some_and(|before| before.ends_with(of_a_name)) {
                continue;
            }
            let after = past_comments(text.get(start + at + keyword.len()..).unwrap_or_default());
            let (called, after) =
                after.strip_prefix('(').map_or((false, after), |inner| (true, past_comments(inner)));
            if !(called && keyword != "from" || statement && keyword != "require") {
                continue;
            }
            let mut chars = after.chars();
            let Some(quote) = chars.next().filter(|c| matches!(c, '"' | '\'' | '`')) else { continue };
            let Some((specifier, _)) = chars.as_str().split_once(quote) else { continue };
            if !specifier.is_empty() && !specifier.contains(char::is_whitespace) && !specifier.contains("${")
            {
                found.push(specifier.to_owned());
            }
        }
    }
    found
}

/// `text` from its first character on that is neither space nor in a comment.
pub(crate) fn past_comments(text: &str) -> &str {
    let mut rest = text.trim_start();
    loop {
        let behind = if rest.starts_with("//") {
            rest.split_once('\n')
        } else if let Some(inside) = rest.strip_prefix("/*") {
            inside.split_once("*/")
        } else {
            return rest;
        };
        rest = behind.map_or("", |(_, behind)| behind.trim_start());
    }
}

fn is_code(file: &str) -> bool {
    CODE.iter().any(|ext| file.ends_with(ext)) && !GENERATED.iter().any(|dir| file.contains(dir))
}

#[cfg(test)]
#[path = "web_graph_tests.rs"]
mod tests;
