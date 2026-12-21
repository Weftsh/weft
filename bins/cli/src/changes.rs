//! How a change to a project reads: its settings changed, an environment variable set or removed, and what a dry
//! run of a deploy or of either would do.

use weft_contracts::{DeployPlan, EnvChanged, EnvCopied, EnvExported, ProjectView};

use crate::done::Changed;

/// A project's settings changed, when the change applies, and the project as it now stands (`details`).
pub(crate) fn updated(project: &ProjectView, changed: &Changed, details: &str) -> String {
    let at_once = changed.freeze || changed.branch_previews;
    let when = match (changed.next_deploy, at_once, changed.freeze, changed.branch_previews) {
        (true, true, true, false) => "when it freezes from now, the rest from its next deploy",
        (true, true, _, _) => "some settings from now, the rest from its next deploy",
        (false, true, _, _) => "from now",
        _ => "from its next deploy",
    };
    format!("Updated {}: {when}\n{details}", project.name)
}

/// What setting or removing a variable did, or in a dry run would do, and what it deployed again to take effect.
pub(crate) fn env_changed(project: &str, changed: &EnvChanged) -> String {
    let name = &changed.name;
    let what = match (changed.removed, changed.dry_run) {
        (Some(true), false) => format!("Removed {name} from {project}."),
        (Some(false), false) => return format!("{project} has no variable {name}: nothing changed."),
        (None, false) => format!("Set {name} for {} on {project}.", targets(changed)),
        (Some(true), true) => format!("Would remove {name} from every environment."),
        (Some(false), true) => return format!("{name} is not set: nothing would change."),
        (None, true) => format!("Would set {name} for {}.", targets(changed)),
    };
    let mut lines = vec![what];
    if changed.redeploys.is_empty() {
        if !changed.dry_run && changed.kept.is_empty() {
            lines.push("It applies from the next deploy.".to_owned());
        }
    } else {
        lines.push(
            if changed.dry_run { "Would deploy again:" } else { "Deploying again so it takes effect:" }
                .to_owned(),
        );
        lines.extend(changed.redeploys.iter().map(|again| {
            let commit = again.commit.get(..12).unwrap_or(&again.commit);
            format!("  {}: {} at {commit}, {}", again.environment, again.branch, again.url)
        }));
    }
    lines.extend(changed.kept.iter().cloned());
    if changed.dry_run {
        lines.push("Nothing was changed.".to_owned());
    }
    lines.join("\n")
}

/// `production (replacing its value) and preview`.
fn targets(changed: &EnvChanged) -> String {
    let each: Vec<String> = changed
        .environments
        .iter()
        .map(|environment| {
            if changed.replaced.contains(environment) {
                format!("{environment} (replacing its value)")
            } else {
                environment.clone()
            }
        })
        .collect();
    each.join(" and ")
}

/// Names copied from another project — never values.
pub(crate) fn env_copied(project: &str, copied: &EnvCopied) -> String {
    let mut parts = Vec::new();
    if copied.dry_run {
        parts.push(format!("Would copy from {} into {project} ({})", copied.from, copied.environment));
    } else {
        parts.push(format!("Copied from {} into {project} ({})", copied.from, copied.environment));
    }
    if !copied.copied.is_empty() {
        parts.push(format!("  new: {}", copied.copied.join(", ")));
    }
    if !copied.overwritten.is_empty() {
        parts.push(format!("  overwritten: {}", copied.overwritten.join(", ")));
    }
    if !copied.skipped.is_empty() {
        parts.push(format!("  skipped (already set): {}", copied.skipped.join(", ")));
    }
    if copied.copied.is_empty() && copied.overwritten.is_empty() && copied.skipped.is_empty() {
        parts.push("  nothing to copy".to_owned());
    }
    parts.join("\n")
}

/// One-time key and decrypt command for a mailed ciphertext — never the blob.
pub(crate) fn env_exported(project: &str, exported: &EnvExported) -> String {
    format!(
        "Emailed encrypted .env for {project} ({count} variable{s}) to {email}\n\
         Filename: {filename}\n\
         One-time key (shown once — not stored or emailed):\n{key}\n\
         Decrypt with:\n{command}",
        count = exported.variable_count,
        s = if exported.variable_count == 1 { "" } else { "s" },
        email = exported.sent_to_masked_email,
        filename = exported.filename,
        key = exported.key,
        command = exported.decrypt_command,
    )
}

/// What a deploy would do: where it would build and serve, what it would replace, what it would get.
pub(crate) fn deploy_plan(project: &str, plan: &DeployPlan) -> String {
    let at = plan.commit.as_deref().map(|commit| format!(" at {}", commit.get(..12).unwrap_or(commit)));
    let at = at.unwrap_or_default();
    let production = plan.environment == "production";
    let how = if production { "to production" } else { "as a preview" };
    let on = plan.server.as_deref().map(|server| format!(", on {server}")).unwrap_or_default();
    let mut lines = vec![format!("Would deploy {}{at} of {project} {how}{on}.", plan.branch)];
    lines.push(match (&plan.replaces, production) {
        (Some(live), true) => {
            format!("It goes live at {} when its build is ready, in place of {live}.", plan.url)
        }
        (None, true) => format!("It goes live at {} when its build is ready.", plan.url),
        (_, false) => format!("It serves at {} once it is built.", plan.url),
    });
    if let Some(why) = &plan.waits {
        lines.push(format!("It would wait: {why}."));
    }
    lines.push(match plan.variables.as_slice() {
        [] => "It gets no environment variables.".to_owned(),
        names => format!("It gets {}.", names.join(", ")),
    });
    lines.push("Nothing was deployed.".to_owned());
    lines.join("\n")
}
