//! The `ConfigSource` contract, run by every config adapter:
//! `weft_testkit::config_source_contract!(VercelJson, &[("vercel.json", "{}")], "vercel.json");`
//! The arguments are the adapter, a minimal repository it reads, and the file whose corruption it reports.

use weft_domain::DeploySpec;
use weft_ports::{ConfigError, ConfigSource, RepoFiles};

/// A repository in memory, so the contract needs nothing from the adapter but the adapter.
struct Files<'a>(&'a [(&'a str, &'a str)]);

impl RepoFiles for Files<'_> {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.0.iter().find(|(p, _)| *p == path).map(|(_, text)| text.as_bytes().to_vec())
    }

    fn exists(&self, path: &str) -> bool {
        let dir = format!("{}/", path.trim_end_matches('/'));
        self.0.iter().any(|(p, _)| *p == path || p.starts_with(&dir))
    }
}

pub fn finds_nothing_in_a_repository_without_its_config(source: &impl ConfigSource) {
    let unrelated = [("README.md", "# hello"), ("package.json", "{\"name\":\"x\"}")];
    assert_eq!(source.load(&Files(&unrelated)), Ok(None));
}

pub fn reads_its_minimal_config_and_names_itself(source: &impl ConfigSource, minimal: &[(&str, &str)]) {
    let spec: DeploySpec = source.load(&Files(minimal)).unwrap().expect("the minimal config is read");
    assert_eq!(spec.source, source.kind());
}

pub fn names_the_file_when_its_config_is_garbage(source: &impl ConfigSource, file: &str) {
    let garbage = [(file, "\u{0}\u{1}{{{ not a config ::: \"")];
    match source.load(&Files(&garbage)) {
        Err(ConfigError::Invalid { file: named, message }) => {
            assert!(named.ends_with(file), "names {named}, not {file}");
            assert!(!message.is_empty());
        }
        other => panic!("garbage in {file} gave {other:?}"),
    }
}

pub fn warns_only_with_a_key_and_a_reason(source: &impl ConfigSource, minimal: &[(&str, &str)]) {
    let spec = source.load(&Files(minimal)).unwrap().unwrap();
    for warning in &spec.warnings {
        assert!(
            !warning.file.is_empty() && !warning.key.is_empty() && !warning.message.is_empty(),
            "{warning:?}"
        );
    }
}

#[macro_export]
macro_rules! config_source_contract {
    ($source:expr, $minimal:expr, $file:expr) => {
        mod config_source_contract {
            #[allow(unused_imports)]
            use super::*;

            #[test]
            fn finds_nothing_in_a_repository_without_its_config() {
                $crate::config_source::finds_nothing_in_a_repository_without_its_config(&$source);
            }

            #[test]
            fn reads_its_minimal_config_and_names_itself() {
                $crate::config_source::reads_its_minimal_config_and_names_itself(&$source, $minimal);
            }

            #[test]
            fn names_the_file_when_its_config_is_garbage() {
                $crate::config_source::names_the_file_when_its_config_is_garbage(&$source, $file);
            }

            #[test]
            fn warns_only_with_a_key_and_a_reason() {
                $crate::config_source::warns_only_with_a_key_and_a_reason(&$source, $minimal);
            }
        }
    };
}
