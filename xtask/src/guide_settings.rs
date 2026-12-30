//! Static gate: every setting the README, the guides and the agent skill name (`WEFT_…`) is one that Weft reads. An
//! operator who sets one that nothing reads is told nothing: Weft goes on with its default (#2039).
//!
//! A setting counts as read where its whole name stands in the code of a file of `READS_THEM` that is no test, in a
//! message as well: what is asked is whether the name is still Weft's, not what is done with it. One put together from
//! parts (`WEFT_{vendor}_TOKEN`) is not seen, and a file in a language `code` does not know reads none.
//!
//! Nor may a guide give the control plane a file in `/etc/weft`: on a server that runs apps too, that folder is the
//! agent's user's to enter and not the control plane's, which then does not start (#2228). Seen where a path there stands
//! right after a `=`, on a line that does not name `agent.env`; a sentence that says it without the `=` is not.

use std::collections::BTreeSet;
use std::path::Path;

use crate::scan::{strip_all_ts_comments, strip_comments_preserving_newlines, strip_hash_comments};
use crate::security::without_tests;
use crate::{public_leaks, test_files};

/// The guides beside every `.md` file directly in `docs/`.
const GUIDES: [&str; 3] = ["README.md", "web/app-sdk/README.md", "skills/weft/SKILL.md"];
const READS_THEM: [&str; 6] = ["bins/", "crates/", "install/", "tools/", "web/app-sdk/src/", ".github/"];
const PREFIX: &str = "WEFT_";
const AGENTS_FOLDER: &str = "/etc/weft";

/// A name as a guide has it, and whether a star stands for the rest of it.
type Setting = (String, bool);

pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let mut named = Vec::new();
    let mut problems = Vec::new();
    for file in files.iter().filter(|file| is_a_guide(file)) {
        let text = match std::fs::read_to_string(root.join(file)) {
            Ok(text) => text,
            // Deleted, and git not told yet.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return vec![format!("{file}: its settings cannot be read: {error}")],
        };
        for (at, line) in (1..).zip(text.lines()) {
            named.extend(names(line).map(|(name, star)| (file, at, (name.to_owned(), star))));
            problems.extend(shut_to_the_control_plane(line).into_iter().map(|path| {
                format!(
                    "{file}:{at}: `{path}` is in a folder that the control plane's user cannot enter where the server runs \
                     apps too: put its file in `/etc/weft-control-plane`, or name `agent.env` on the line if it is the agent's"
                )
            }));
        }
    }
    let unread = unread(root, files, named.iter().map(|(_, _, setting)| setting.clone()).collect());
    let unread = named.into_iter().filter(|(_, _, setting)| unread.contains(setting));
    problems.extend(unread.map(|(file, at, (name, star))| {
        let star = if star { "*" } else { "" };
        format!(
            "{file}:{at}: nothing in Weft reads `{name}{star}`, so whoever sets it is told nothing: write the name the \
             code has now, or take it out"
        )
    }));
    problems
}

/// Each path in the agent's folder that `line` sets something to. The settings themselves (`.env`) are read by systemd,
/// as root.
fn shut_to_the_control_plane(line: &str) -> Vec<&str> {
    if line.contains("agent.env") {
        return Vec::new();
    }
    let in_a_path = |c: char| c.is_ascii_alphanumeric() || "/-_.".contains(c);
    let set_to = line.split('=').skip(1).map(|value| value.trim_start_matches(['"', '\'']));
    set_to
        .filter_map(|value| value.split(|c| !in_a_path(c)).next())
        .map(|path| path.trim_end_matches('.'))
        .filter(|path| {
            path.strip_prefix(AGENTS_FOLDER).is_some_and(|in_it| in_it.is_empty() || in_it.starts_with('/'))
        })
        .filter(|path| !path.ends_with(".env"))
        .collect()
}

fn is_a_guide(file: &str) -> bool {
    let in_docs = file.strip_prefix("docs/").is_some_and(|name| name.ends_with(".md") && !name.contains('/'));
    in_docs || GUIDES.contains(&file)
}

/// Those of `settings` that no file of `files` reads.
fn unread(root: &Path, files: &[String], mut settings: BTreeSet<Setting>) -> BTreeSet<Setting> {
    let stands_in = |(name, star): &Setting, text: &str| {
        names(text).any(|(known, _)| if *star { known.starts_with(name.as_str()) } else { known == name })
    };
    for file in
        files.iter().filter(|file| READS_THEM.iter().any(|at| file.starts_with(at)) && !is_a_test(file))
    {
        let Some(code) = code(file) else { continue };
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        // Most files hold none that is still looked for, and reading comments out of every one is most of what this check
        // would take.
        if text.contains(PREFIX) && settings.iter().any(|setting| stands_in(setting, &text)) {
            let code = code(&text);
            settings.retain(|setting| !stands_in(setting, &code));
        }
    }
    settings
}

fn is_a_test(file: &str) -> bool {
    file.contains("/tests/") || public_leaks::rust_test_file(file) || test_files::is_a_test(file)
}

/// What takes the comments, and what only tests build, out of a file of this name.
fn code(file: &str) -> Option<fn(&str) -> String> {
    let name = file.rsplit('/').next().unwrap_or(file);
    match name.rsplit_once('.').map(|(_, extension)| extension) {
        Some("rs") => Some(|text| without_tests(&strip_comments_preserving_newlines(text))),
        Some("mjs" | "cjs" | "js" | "ts") => Some(strip_all_ts_comments),
        // One without an extension is a script or the Caddyfile.
        Some("sh" | "py" | "yml" | "yaml" | "env") | None => Some(strip_hash_comments),
        Some(_) => None,
    }
}

/// Each whole name in `text`, and whether a star stands for the rest of it. The stars of `**WEFT_TOKEN**` make it bold.
fn names(text: &str) -> impl Iterator<Item = (&str, bool)> {
    let in_a_name = |c: char| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_';
    text.match_indices(PREFIX).filter_map(move |(at, _)| {
        let (before, here) = text.split_at_checked(at)?;
        let end = here.find(|c| !in_a_name(c)).unwrap_or(here.len());
        let (name, after) = here.split_at_checked(end)?;
        let whole = !before.ends_with(in_a_name) && name.len() > PREFIX.len();
        whole.then_some((name, after.starts_with('*') && !before.ends_with('*')))
    })
}

#[cfg(test)]
#[path = "guide_settings_tests.rs"]
mod tests;
