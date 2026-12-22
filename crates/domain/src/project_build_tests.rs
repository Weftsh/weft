use super::*;
use crate::deploy_spec::{ConfigKind, Service, ServiceKind};

fn settings(pairs: &[(BuildSetting, &str)]) -> ProjectBuild {
    let mut build = ProjectBuild::default();
    for (setting, value) in pairs {
        build.set(*setting, value).unwrap();
    }
    build
}

#[test]
fn sets_and_clears_each_setting() {
    let mut build = settings(&[(BuildSetting::Build, " npm run export "), (BuildSetting::Output, "out/")]);
    assert_eq!(build.build_command.as_deref(), Some("npm run export"));
    assert_eq!(build.output_directory.as_deref(), Some("out"));
    assert!(!build.is_empty());
    build.set(BuildSetting::Build, "").unwrap();
    build.set(BuildSetting::Output, "  ").unwrap();
    assert!(build.is_empty());
}

#[test]
fn reads_the_project_directory_itself_as_an_output_directory() {
    assert_eq!(settings(&[(BuildSetting::Output, ".")]).output_directory.as_deref(), Some("."));
}

#[test]
fn refuses_an_output_directory_outside_the_project() {
    let mut build = ProjectBuild::default();
    for outside in ["../elsewhere", "/etc", "dist/../../x", ".git"] {
        assert_eq!(
            build.set(BuildSetting::Output, outside),
            Err(ProjectBuildError::Output(outside.to_owned())),
            "{outside}"
        );
    }
    assert!(build.is_empty());
}

#[test]
fn refuses_a_command_of_more_than_one_line_or_too_long() {
    let mut build = ProjectBuild::default();
    assert_eq!(
        build.set(BuildSetting::Build, "npm ci\nnpm run build"),
        Err(ProjectBuildError::Command("build command"))
    );
    assert!(build.set(BuildSetting::Install, &"x".repeat(MOST_COMMAND_CHARS)).is_ok());
    assert_eq!(
        build.set(BuildSetting::Install, &"x".repeat(MOST_COMMAND_CHARS + 1)),
        Err(ProjectBuildError::Command("install command"))
    );
}

#[test]
fn fills_what_the_repository_left_unset_and_names_what_it_set_otherwise() {
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    spec.build.build_command = Some("npm run build".to_owned());
    spec.build.output_directory = Some("dist".into());
    spec.fill_from_project(&settings(&[
        (BuildSetting::Install, "pnpm install"),
        (BuildSetting::Build, "exit 1"),
        (BuildSetting::Output, "dist"),
        (BuildSetting::Dev, "pnpm dev"),
    ]));
    assert_eq!(spec.build.install_command.as_deref(), Some("pnpm install"));
    assert_eq!(spec.build.build_command.as_deref(), Some("npm run build"));
    assert_eq!(spec.build.output_directory, Some("dist".into()));
    assert_eq!(spec.build.dev_command.as_deref(), Some("pnpm dev"));
    let said: Vec<(&str, &str, &str)> =
        spec.warnings.iter().map(|w| (w.file.as_str(), w.key.as_str(), w.message.as_str())).collect();
    assert_eq!(
        said,
        [("vercel.json", "buildCommand", "set here, so the project's build command `exit 1` is not used")]
    );
}

#[test]
fn serves_no_output_directory_beside_an_app_the_repository_runs() {
    let mut spec = DeploySpec::empty(ConfigKind::Procfile);
    spec.services.push(Service {
        name: "web".to_owned(),
        command: "node server.js".to_owned(),
        kind: ServiceKind::Web,
    });
    spec.fill_from_project(&settings(&[(BuildSetting::Output, "out")]));
    assert_eq!(spec.build.output_directory, None);
    assert_eq!(spec.warnings.len(), 1);
    assert!(spec.warnings[0].message.contains("output directory `out` is not served"), "{:?}", spec.warnings);
}

#[test]
fn sets_normalizes_and_clears_dockerfile_path() {
    let mut build = settings(&[(BuildSetting::Dockerfile, " ci_cd/Dockerfile ")]);
    assert_eq!(build.dockerfile_path.as_deref(), Some("ci_cd/Dockerfile"));
    assert_eq!(build.custom_dockerfile(), Some("ci_cd/Dockerfile"));
    assert!(!build.dockerfile_disabled());
    assert!(!build.has_command_settings());

    build.set(BuildSetting::Dockerfile, "NONE").unwrap();
    assert_eq!(build.dockerfile_path.as_deref(), Some("none"));
    assert_eq!(build.custom_dockerfile(), None);
    assert!(build.dockerfile_disabled());

    build.set(BuildSetting::Dockerfile, "").unwrap();
    assert!(build.is_empty());
}

#[test]
fn refuses_invalid_or_traversing_dockerfile_paths() {
    let mut build = ProjectBuild::default();
    for bad in [
        "/etc/Dockerfile",
        "../Dockerfile",
        "ci_cd/../Dockerfile",
        "ci_cd//Dockerfile",
        "ci_cd/./Dockerfile",
        "./Dockerfile",
        "ci_cd/Dockerfile/",
        ".",
        "..",
        "ci_cd\\Dockerfile",
        ".git/Dockerfile",
        "ci_cd/Dockerfile\nRUN id",
    ] {
        assert_eq!(
            build.set(BuildSetting::Dockerfile, bad),
            Err(ProjectBuildError::Dockerfile(bad.to_owned())),
            "{bad:?}"
        );
    }
    // buildah puts these through the C preprocessor, whose `#include` reads the server's files into the log.
    for template in ["Dockerfile.in", "deploy/Containerfile.in", ".in"] {
        assert_eq!(
            build.set(BuildSetting::Dockerfile, template),
            Err(ProjectBuildError::DockerfileTemplate(template.to_owned())),
        );
    }
    assert!(build.set(BuildSetting::Dockerfile, &"a".repeat(MOST_DOCKERFILE_CHARS + 1)).is_err());
    assert!(build.is_empty());
}

#[test]
fn sets_and_clears_node_version_including_auto() {
    let mut build = settings(&[(BuildSetting::Node, " 22.x ")]);
    assert_eq!(build.node_version.as_deref(), Some("22.x"));
    assert_eq!(build.node_ask().map(|ask| ask.to_string()).as_deref(), Some("22.x (node_version)"));
    assert!(!build.has_command_settings());

    build.set(BuildSetting::Node, "AUTO").unwrap();
    assert!(build.is_empty());

    build.set(BuildSetting::Node, "20").unwrap();
    assert_eq!(build.node_version.as_deref(), Some("20"));
    build.set(BuildSetting::Node, "").unwrap();
    assert!(build.is_empty());
}

#[test]
fn refuses_invalid_or_empty_node_versions() {
    let mut build = ProjectBuild::default();
    for bad in ["", " ", "not-a-version", "15.99.x.y", "../22", "22\n20", "\0"] {
        let trimmed = bad.trim();
        if trimmed.is_empty() {
            assert!(build.set(BuildSetting::Node, bad).is_ok(), "{bad:?}");
            assert!(build.is_empty());
            continue;
        }
        assert_eq!(
            build.set(BuildSetting::Node, bad),
            Err(ProjectBuildError::Node(trimmed.to_owned())),
            "{bad:?}"
        );
    }
    assert!(build.set(BuildSetting::Node, &"2".repeat(MOST_NODE_VERSION_CHARS + 1)).is_err());
    for ok in ["20", "22", "24", "22.x", "22.14.0", ">=18 <23", "lts/*", "lts/jod", "node"] {
        build.set(BuildSetting::Node, ok).unwrap_or_else(|e| panic!("{ok}: {e}"));
        assert_eq!(build.node_version.as_deref(), Some(ok));
    }
}

#[test]
fn settings_nobody_can_read_name_a_dockerfile_no_repository_has_until_they_are_set_again() {
    let mut build = ProjectBuild::unreadable();
    assert!(!build.is_empty() && !build.dockerfile_disabled());
    let path = build.custom_dockerfile().unwrap().to_owned();
    build.set(BuildSetting::Dockerfile, &path).unwrap();
    assert_eq!(build, ProjectBuild::unreadable(), "kept and read back as any path is");
    build.set(BuildSetting::Dockerfile, "").unwrap();
    assert!(build.is_empty());
}
