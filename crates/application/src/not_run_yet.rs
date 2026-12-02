//! What a deploy asks for that Weft reads but does not do yet. Each becomes a warning on the deploy, so
//! nothing is skipped silently. An entry here goes when its feature lands.

use weft_domain::DeploySpec;

/// Adds a warning for each part of `spec` that is read but not acted on yet.
pub fn note_what_is_not_run_yet(spec: &mut DeploySpec) {
    let file = spec.source.file();
    let mut notes = Vec::new();
    if !spec.functions.is_empty() {
        notes.push(("functions", "read, but not applied yet: the app's processes run without them"));
    }
    // Images are optimised at /_vercel/image (decision 0022), but only the deployment's own.
    if spec.images.as_ref().is_some_and(|images| !images.remote_hosts.is_empty()) {
        notes.push((
            "images.remotePatterns",
            "read, but remote images are not optimised yet: only the deployment's own",
        ));
    }
    if spec.branches.ignore_command.is_some() {
        notes.push(("ignoreCommand", "read, but not run yet: every deploy builds"));
    }
    if !spec.branches.deployments_enabled || !spec.branches.per_branch.is_empty() {
        notes.push(("git.deploymentEnabled", "read, but not applied yet: every branch deploys"));
    }
    for (key, message) in notes {
        spec.warn(file, key, message);
    }
}

#[cfg(test)]
mod tests {
    use weft_domain::{ConfigKind, ImageSettings};

    use super::*;

    #[test]
    fn warns_for_each_part_read_but_not_run() {
        let mut spec = DeploySpec::empty(ConfigKind::Vercel);
        spec.images = Some(ImageSettings {
            remote_hosts: vec!["cdn.example.com".to_owned()],
            ..ImageSettings::default()
        });
        spec.branches.deployments_enabled = false;
        note_what_is_not_run_yet(&mut spec);
        let keys: Vec<(&str, &str)> =
            spec.warnings.iter().map(|w| (w.file.as_str(), w.key.as_str())).collect();
        assert_eq!(
            keys,
            [("vercel.json", "images.remotePatterns"), ("vercel.json", "git.deploymentEnabled")]
        );
    }

    #[test]
    fn says_nothing_of_images_it_optimises() {
        let mut spec = DeploySpec::empty(ConfigKind::Vercel);
        spec.images = Some(ImageSettings { sizes: vec![640], ..ImageSettings::default() });
        note_what_is_not_run_yet(&mut spec);
        assert!(spec.warnings.is_empty(), "{:?}", spec.warnings);
    }

    #[test]
    fn says_nothing_about_a_plain_deploy() {
        let mut spec = DeploySpec::empty(ConfigKind::Procfile);
        note_what_is_not_run_yet(&mut spec);
        assert!(spec.warnings.is_empty());
    }
}
