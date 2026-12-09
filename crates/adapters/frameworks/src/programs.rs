//! Hugo's and Zola's presets (decision 0157): sites built by a program the server fetches as it fetches Node, so a
//! repository needs no `package.json` to use one, and the folder Hugo builds into, which its config may name.

use std::path::{Component, Path};

use weft_domain::{BuildSettings, Preset, ProgramAsk, SiteProgram, ToolchainAsk};
use weft_ports::RepoFiles;

use crate::statics::{self, StaticSite};

/// Hugo's config files, in the order Hugo reads them: it reads only the first it finds.
const HUGO_CONFIGS: [&str; 6] =
    ["hugo.toml", "hugo.yaml", "hugo.json", "config.toml", "config.yaml", "config.json"];

/// The preset for a repository with no `package.json`: Hugo's or Zola's, as `vercel.json`'s `framework` names it or as
/// its files say. Nothing installs; the program builds.
pub(crate) fn without_package(files: &dyn RepoFiles, named: Option<&str>) -> Option<Preset> {
    let site = match named {
        Some(id) => statics::named(id),
        None => statics::detect_program(files),
    }?;
    let program = site.program?;
    let ask = ToolchainAsk { node: None, manager: None, bun: None, program: Some(ProgramAsk::of(program)) };
    let build = BuildSettings {
        toolchain_ask: Some(ask),
        build_command: Some(site.build.to_owned()),
        framework: Some(site.id.to_owned()),
        output_directory: Some(output(site, files)),
        ..BuildSettings::default()
    };
    Some(Preset { build, services: Vec::new(), warnings: Vec::new() })
}

/// The folder `site` builds into: Hugo's the `publishDir` its config names, else the preset's.
pub(crate) fn output(site: &StaticSite, files: &dyn RepoFiles) -> String {
    if site.program != Some(SiteProgram::Hugo) {
        return site.output.to_owned();
    }
    let config = HUGO_CONFIGS.iter().find_map(|name| Some((*name, files.read(name)?)));
    config
        .and_then(|(name, bytes)| publish_dir(name, &String::from_utf8_lossy(&bytes)))
        .unwrap_or_else(|| site.output.to_owned())
}

/// The `publishDir` Hugo's config file `name` holds (its keys are read whatever their case, as Hugo reads them), when it
/// is a folder inside the repository. Read as text, never run.
fn publish_dir(name: &str, text: &str) -> Option<String> {
    let value = if name.ends_with(".json") {
        let config: serde_json::Value = serde_json::from_str(text).ok()?;
        let object = config.as_object()?;
        let found = object.iter().find(|(key, _)| key.eq_ignore_ascii_case("publishDir"));
        found?.1.as_str()?.to_owned()
    } else {
        let separator = if name.ends_with(".toml") { '=' } else { ':' };
        // A TOML table or an indented YAML line is no longer the top of the config, where `publishDir` is.
        let top = text.lines().take_while(|line| !line.trim_start().starts_with('['));
        let line = top.filter(|line| !line.starts_with([' ', '\t'])).find_map(|line| {
            let (key, value) = line.split_once(separator)?;
            key.trim().trim_matches(['"', '\'']).eq_ignore_ascii_case("publishDir").then_some(value)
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
