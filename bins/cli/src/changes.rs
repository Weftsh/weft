//! How a change to a project reads: its settings changed, an environment variable set or removed, and what a dry
//! run of a deploy or of either would do.

use weft_contracts::{DeployPlan, EnvChanged, EnvCopied, EnvExported, ProjectView, RedeployView};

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
        (None, false) => format!("Set {name} for {} on {project}.{}", targets(changed), taken_away(changed)),
        (Some(true), true) => format!("Would remove {name} from every environment."),
        (Some(false), true) => return format!("{name} is not set: nothing would change."),
        (None, true) => format!("Would set {name} for {}.{}", targets(changed), taken_away(changed)),
    };
    let mut lines = vec![what];
    if changed.redeploys.is_empty() {
        let kept_all = changed.removed.is_none()
            && changed.removed_from.is_empty()
            && changed.unchanged.len() == changed.environments.len();
        if !changed.dry_run && changed.kept.is_empty() && !kept_all {
            lines.push("It applies from the next deploy.".to_owned());
        }
    }
    lines.extend(deploying_again(&changed.redeploys, changed.dry_run));
    lines.extend(changed.kept.iter().cloned());
    if changed.dry_run {
        lines.push("Nothing was changed.".to_owned());
    }
    lines.join("\n")
}

/// What a change to variables deploys again, or in a dry run would; nothing where it deploys nothing.
pub(crate) fn deploying_again(redeploys: &[RedeployView], dry_run: bool) -> Vec<String> {
    if redeploys.is_empty() {
        return Vec::new();
    }
    let what = if dry_run { "Would deploy again:" } else { "Deploying again so it takes effect:" };
    let each = redeploys.iter().map(|again| {
        let commit = again.commit.get(..12).unwrap_or(&again.commit);
        format!("  {}: {} at {commit}, {}", again.environment, again.branch, again.url)
    });
    std::iter::once(what.to_owned()).chain(each).collect()
}

/// ` Removed from preview.`, where a change was for the other environment only.
fn taken_away(changed: &EnvChanged) -> String {
    let verb = if changed.dry_run { "Would be removed" } else { "Removed" };
    match changed.removed_from.join(" and ").as_str() {
        "" => String::new(),
        from => format!(" {verb} from {from}."),
    }
}

/// `production (replacing its value) and preview (keeping its value)`.
fn targets(changed: &EnvChanged) -> String {
    let each: Vec<String> = changed
        .environments
        .iter()
        .map(|environment| {
            if changed.replaced.contains(environment) {
                format!("{environment} (replacing its value)")
            } else if changed.unchanged.contains(environment) {
                format!("{environment} (keeping its value)")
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

#[cfg(test)]
mod tests {
    use super::*;

    fn changed(input: serde_json::Value) -> String {
        env_changed("shop", &serde_json::from_value(input).unwrap())
    }

    #[test]
    fn an_edit_says_which_environments_keep_their_value_and_which_lost_it() {
        let both = serde_json::json!({"name": "KEY", "environments": ["production", "preview"],
            "unchanged": ["production", "preview"]});
        assert_eq!(
            changed(both),
            "Set KEY for production (keeping its value) and preview (keeping its value) on shop."
        );
        let only = |dry_run: bool| {
            changed(serde_json::json!({"name": "KEY", "environments": ["production"], "dry_run": dry_run,
                "unchanged": ["production"], "removed_from": ["preview"]}))
        };
        assert_eq!(
            only(false),
            "Set KEY for production (keeping its value) on shop. Removed from preview.\nIt applies from the next deploy."
        );
        assert_eq!(
            only(true),
            "Would set KEY for production (keeping its value). Would be removed from preview.\nNothing was changed."
        );
    }
}
