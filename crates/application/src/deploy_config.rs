//! Which configuration a deploy follows (PRD, "Config precedence"): `platform.json` → `vercel.json` →
//! Procfile → Dockerfile → framework detection. After a build, `.vercel/output` comes first.

use weft_domain::DeploySpec;
use weft_ports::{ConfigError, ConfigSource, RepoFiles};

/// The spec from the highest-precedence source that finds its config, or `None` when none does (framework
/// detection then decides). Every lower-precedence config that is also present is named in a warning, so
/// nothing is skipped silently.
pub fn resolve_config(
    sources: &[&dyn ConfigSource],
    files: &dyn RepoFiles,
) -> Result<Option<DeploySpec>, ConfigError> {
    let mut ordered: Vec<&dyn ConfigSource> = sources.to_vec();
    ordered.sort_by_key(|source| source.kind());
    let mut chosen: Option<DeploySpec> = None;
    for source in ordered {
        let Some(found) = source.load(files)? else { continue };
        match &mut chosen {
            None => chosen = Some(found),
            Some(spec) => {
                let message =
                    format!("present, but {} takes precedence, so it is not used", spec.source.file());
                spec.warn(found.source.file(), "(whole file)", &message);
            }
        }
    }
    Ok(chosen)
}

#[cfg(test)]
mod tests {
    use weft_adapter_config_procfile::Procfile;
    use weft_adapter_config_vercel::VercelJson;
    use weft_adapter_fakes::MemoryFiles;
    use weft_domain::ConfigKind;

    use super::*;

    const SOURCES: [&dyn ConfigSource; 2] = [&Procfile, &VercelJson];

    #[test]
    fn follows_vercel_json_over_a_procfile_and_says_so() {
        let files =
            MemoryFiles::new(&[("vercel.json", r#"{"buildCommand": "make"}"#), ("Procfile", "web: x")]);
        let spec = resolve_config(&SOURCES, &files).unwrap().unwrap();
        assert_eq!(spec.source, ConfigKind::Vercel);
        assert!(spec.services.is_empty());
        let warning = &spec.warnings[0];
        assert_eq!((warning.file.as_str(), warning.key.as_str()), ("Procfile", "(whole file)"));
        assert_eq!(warning.message, "present, but vercel.json takes precedence, so it is not used");
    }

    #[test]
    fn falls_back_to_the_procfile_alone() {
        let spec = resolve_config(&SOURCES, &MemoryFiles::new(&[("Procfile", "web: x")])).unwrap().unwrap();
        assert_eq!(spec.source, ConfigKind::Procfile);
        assert!(spec.warnings.is_empty());
    }

    #[test]
    fn leaves_a_repository_with_no_config_to_framework_detection() {
        assert_eq!(resolve_config(&SOURCES, &MemoryFiles::new(&[("index.html", "<h1>hi</h1>")])), Ok(None));
    }

    #[test]
    fn stops_on_a_broken_config_even_when_another_would_do() {
        let files = MemoryFiles::new(&[("vercel.json", "{"), ("Procfile", "web: x")]);
        assert!(
            matches!(resolve_config(&SOURCES, &files), Err(ConfigError::Invalid { file, .. }) if file == "vercel.json")
        );
    }
}
