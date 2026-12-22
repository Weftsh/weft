//! The presets a repository needs no `package.json` for: Hugo's and Zola's (decision 0157), sites built by a program the
//! server fetches as it fetches Node, and Jekyll's and Middleman's (decision 0158), built on Ruby's system, with the
//! gems a `Gemfile` names installed by Bundler; and the folder Hugo or Jekyll builds into, which its config may name.

use std::path::{Component, Path};

use weft_domain::{BuildSettings, BuildSystem, Preset, ProgramAsk, SiteProgram, ToolchainAsk};
use weft_ports::RepoFiles;

use crate::statics::{self, StaticSite};

/// Hugo's config files, in the order Hugo reads them: it reads only the first it finds.
const HUGO_CONFIGS: [&str; 6] =
    ["hugo.toml", "hugo.yaml", "hugo.json", "config.toml", "config.yaml", "config.json"];
/// Jekyll's config.
const JEKYLL_CONFIG: &str = "_config.yml";

/// The preset for a repository with no `package.json`: Hugo's, Jekyll's, Middleman's or Zola's, as `vercel.json`'s
/// `framework` names it or as its files say. Bundler installs a `Gemfile`'s gems; the program builds.
pub(crate) fn without_package(files: &dyn RepoFiles, named: Option<&str>) -> Option<Preset> {
    let site = match named {
        Some(id) => statics::named(id),
        None => statics::detect_without_package(files),
    }?;
    if site.program.is_none() && site.system.is_none() {
        return None;
    }
    let ask = site.program.map(|program| ToolchainAsk {
        node: None,
        manager: None,
        bun: None,
        program: Some(ProgramAsk::of(program)),
    });
    let build = BuildSettings {
        toolchain_ask: ask,
        system: site.system,
        install_command: install(site.system, files, None),
        build_command: Some(site.build.to_owned()),
        framework: Some(site.id.to_owned()),
        output_directory: Some(output(site, files).into()),
        ..BuildSettings::default()
    };
    Some(Preset { build, services: Vec::new(), warnings: Vec::new() })
}

/// A build's install: Bundler's of the gems a `Gemfile` names, for a site built on a system that has Bundler, then
/// `then` (the package manager's), as Vercel's builds install them (decision 0158).
pub(crate) fn install(
    system: Option<BuildSystem>,
    files: &dyn RepoFiles,
    then: Option<String>,
) -> Option<String> {
    if system.is_none() || !files.exists("Gemfile") {
        return then;
    }
    Some(then.map_or_else(|| "bundle install".to_owned(), |then| format!("bundle install && {then}")))
}

/// The folder `site` builds into: Hugo's the `publishDir` its config names, Jekyll's the `destination`, else the
/// preset's.
pub(crate) fn output(site: &StaticSite, files: &dyn RepoFiles) -> String {
    let named = if site.program == Some(SiteProgram::Hugo) {
        let config = HUGO_CONFIGS.iter().find_map(|name| Some((*name, files.read(name)?)));
        config.and_then(|(name, bytes)| folder_in(name, &String::from_utf8_lossy(&bytes), "publishDir", true))
    } else if site.id == "jekyll" {
        let config = files.read(JEKYLL_CONFIG);
        config.and_then(|bytes| {
            folder_in(JEKYLL_CONFIG, &String::from_utf8_lossy(&bytes), "destination", false)
        })
    } else {
        None
    };
    named.unwrap_or_else(|| site.output.to_owned())
}

/// The folder the config file `name` names by `key` at its top (whatever the key's case, where `any_case`, as Hugo reads
/// its keys), when it is a folder inside the repository. Read as text, never run.
fn folder_in(name: &str, text: &str, key: &str, any_case: bool) -> Option<String> {
    let is_key = |found: &str| if any_case { found.eq_ignore_ascii_case(key) } else { found == key };
    let value = if name.ends_with(".json") {
        let config: serde_json::Value = serde_json::from_str(text).ok()?;
        let object = config.as_object()?;
        let found = object.iter().find(|(found, _)| is_key(found));
        found?.1.as_str()?.to_owned()
    } else {
        let separator = if name.ends_with(".toml") { '=' } else { ':' };
        // A TOML table or an indented YAML line is no longer the top of the config, where the key is.
        let top = text.lines().take_while(|line| !line.trim_start().starts_with('['));
        let line = top.filter(|line| !line.starts_with([' ', '\t'])).find_map(|line| {
            let (found, value) = line.split_once(separator)?;
            is_key(found.trim().trim_matches(['"', '\''])).then_some(value)
        })?;
        unquoted(line.trim())
    };
    let folder = value.trim_end_matches('/');
    let path = Path::new(folder);
    let inside = !folder.is_empty()
        && path.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    inside.then(|| folder.trim_start_matches("./").to_owned())
}

/// A TOML or YAML value without its quotes, or up to its comment where it has none.
fn unquoted(value: &str) -> String {
    for quote in ['"', '\''] {
        if let Some(rest) = value.strip_prefix(quote) {
            return rest.split(quote).next().unwrap_or_default().to_owned();
        }
    }
    value.split(" #").next().unwrap_or_default().trim().to_owned()
}
