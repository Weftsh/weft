//! The contract every framework detector passes, in one line:
//! `weft_testkit::framework_detector_contract!(PackageJson);`

use weft_ports::{ConfigError, FrameworkDetector, RepoFiles};

/// A repository in memory, so the contract needs nothing from the detector but the detector.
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

pub fn finds_nothing_without_a_package_json(detector: &impl FrameworkDetector) {
    let site = [("index.html", "<h1>hi</h1>"), ("vercel.json", "{}")];
    assert_eq!(detector.detect(&Files(&site), None), Ok(None));
}

pub fn installs_any_package_json(detector: &impl FrameworkDetector) {
    let bare = [("package.json", "{\"name\":\"x\"}")];
    let preset = detector.detect(&Files(&bare), None).unwrap().expect("a package.json is detected");
    assert!(preset.build.install_command.is_some(), "{preset:?}");
}

pub fn uses_the_framework_it_is_told_to(detector: &impl FrameworkDetector) {
    let vite = [("package.json", "{\"devDependencies\":{\"vite\":\"6.0.0\"}}")];
    let preset = detector.detect(&Files(&vite), Some("other")).unwrap().unwrap();
    assert_eq!(preset.build.framework.as_deref(), Some("other"), "{preset:?}");
}

pub fn either_serves_files_or_runs_an_app(detector: &impl FrameworkDetector) {
    for package in [
        "{\"dependencies\":{\"next\":\"15.0.0\"}}",
        "{\"devDependencies\":{\"astro\":\"5.0.0\"}}",
        "{\"scripts\":{\"start\":\"node server.js\"}}",
    ] {
        let preset = detector.detect(&Files(&[("package.json", package)]), None).unwrap().unwrap();
        assert!(
            preset.build.output_directory.is_none() || preset.services.is_empty(),
            "{package} gives both files and an app: {preset:?}"
        );
    }
}

pub fn names_package_json_when_it_is_garbage(detector: &impl FrameworkDetector) {
    match detector.detect(&Files(&[("package.json", "{ not json")]), None) {
        Err(ConfigError::Invalid { file, message }) => {
            assert_eq!(file, "package.json");
            assert!(!message.is_empty());
        }
        other => panic!("garbage in package.json gave {other:?}"),
    }
}

#[macro_export]
macro_rules! framework_detector_contract {
    ($detector:expr) => {
        mod framework_detector_contract {
            #[allow(unused_imports)]
            use super::*;

            #[test]
            fn finds_nothing_without_a_package_json() {
                $crate::framework_detector::finds_nothing_without_a_package_json(&$detector);
            }

            #[test]
            fn installs_any_package_json() {
                $crate::framework_detector::installs_any_package_json(&$detector);
            }

            #[test]
            fn uses_the_framework_it_is_told_to() {
                $crate::framework_detector::uses_the_framework_it_is_told_to(&$detector);
            }

            #[test]
            fn either_serves_files_or_runs_an_app() {
                $crate::framework_detector::either_serves_files_or_runs_an_app(&$detector);
            }

            #[test]
            fn names_package_json_when_it_is_garbage() {
                $crate::framework_detector::names_package_json_when_it_is_garbage(&$detector);
            }
        }
    };
}
