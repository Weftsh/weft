//! Builds from a Dockerfile (decision 0077), through `run_build`, with the fake image builder.

use weft_adapter_config_dockerfile::Dockerfile;
use weft_adapter_fakes::FakeImageBuilder;
use weft_domain::{ImageConfig, ServiceKind};
use weft_ports::ImageBuildError;

use super::*;

const IMAGE_CONFIGS: [&dyn ConfigSource; 3] = [&VercelJson, &Procfile, &Dockerfile];

/// Reads the checkout from disk, Dockerfile and all.
fn open_all(dir: &Path) -> Box<dyn RepoFiles> {
    let files: Vec<(String, String)> = ["vercel.json", "Procfile", "package.json", "Dockerfile"]
        .iter()
        .filter_map(|name| std::fs::read_to_string(dir.join(name)).ok().map(|t| ((*name).to_owned(), t)))
        .collect();
    let pairs: Vec<(&str, &str)> = files.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
    Box::new(MemoryFiles::new(&pairs))
}

/// Builds acme/shop with these files, the image built by `images`; the checkout is kept for a look.
fn build_image(
    files: &[(&str, &str)],
    env: &BTreeMap<String, String>,
    images: Option<&dyn ImageBuilder>,
) -> (BuildOutcome, ScriptedRunner, TempDir) {
    build_image_as(files, env, images, false)
}

fn build_image_as(
    files: &[(&str, &str)],
    env: &BTreeMap<String, String>,
    images: Option<&dyn ImageBuilder>,
    worker_only: bool,
) -> (BuildOutcome, ScriptedRunner, TempDir) {
    let source = FixtureSource::new("acme/shop", files);
    let runner = ScriptedRunner::default();
    let dir = TempDir::new("server-build-image");
    let repo = RepoRef::parse("acme/shop").unwrap();
    let log = dir.path().join("build.log");
    let request = BuildRequest {
        repo: &repo,
        branch: "main",
        commit: None,
        token: None,
        workdir: dir.path(),
        root: None,
        timeout: Duration::from_secs(60),
        env,
        log: Some(&log),
        pushed: false,
        production: true,
        release: ReleaseCommand::First,
        image: "localhost/weft-prj_shop",
        toolchain: None,
        settings: None,
        worker_only,
        deployment: crate::Deployment::default(),
    };
    let tools = BuildTools {
        source: &source,
        runner: &runner,
        release: &runner,
        open: &open_all,
        configs: &IMAGE_CONFIGS,
        detector: &PackageJson,
        images,
        cache: None,
        toolchains: None,
        say: &|_| {},
        hooks: None,
        systems: None,
    };
    let outcome = run_build(&request, &tools);
    (outcome, runner, dir)
}

const NODE_APP: &str =
    "FROM node:22-alpine\nWORKDIR /app\nCOPY . .\nEXPOSE 3000\nCMD [\"node\", \"server.js\"]";

#[test]
fn builds_the_image_and_runs_it_as_the_apps_one_web_process() {
    let package = r#"{"scripts": {"build": "tsc", "start": "node dist/server.js"}}"#;
    let files = [("Dockerfile", NODE_APP), ("server.js", "// the app"), ("package.json", package)];
    let (outcome, runner, dir) = build_image(&files, &BTreeMap::new(), Some(&FakeImageBuilder));
    assert_eq!(outcome.result, Ok(()));
    assert!(runner.ran().is_empty(), "nothing from package.json runs: {:?}", runner.ran());
    let spec = outcome.spec.unwrap();
    let image = spec.image.clone().unwrap();
    assert_eq!(
        (image.args(), image.port(), image.working_dir()),
        (vec!["node".into(), "server.js".into()], 3000, "/app")
    );
    let web: Vec<(&str, ServiceKind)> = spec.services.iter().map(|s| (s.name.as_str(), s.kind)).collect();
    assert_eq!(web, [("web", ServiceKind::Web)]);
    assert_eq!(spec.services[0].command, "node server.js");
    assert!(
        dir.path().join(ImageConfig::ROOTFS).join("app/server.js").is_file(),
        "its filesystem is in the checkout"
    );
    let log = std::fs::read_to_string(dir.path().join("build.log")).unwrap();
    assert!(log.contains("STEP 3/5: COPY . ."), "the image's build is in the build log:\n{log}");
}

#[test]
fn builds_a_worker_only_image_as_one_worker_process() {
    let files = [("Dockerfile", NODE_APP), ("server.js", "// the worker")];
    let (outcome, _, _) = build_image_as(&files, &BTreeMap::new(), Some(&FakeImageBuilder), true);
    assert_eq!(outcome.result, Ok(()));
    let spec = outcome.spec.unwrap();
    assert!(spec.web().is_none(), "no HTTP service");
    let workers: Vec<(&str, ServiceKind)> = spec.services.iter().map(|s| (s.name.as_str(), s.kind)).collect();
    assert_eq!(workers, [("worker", ServiceKind::Worker)]);
    assert_eq!(spec.services[0].command, "node server.js");
    assert!(spec.image.is_some());
}

#[test]
fn hands_the_projects_build_variables_to_the_dockerfiles_args() {
    let dockerfile = "FROM node:22\nARG API_URL\nENV API_URL=$API_URL\nCMD node server.js";
    let env = BTreeMap::from([("API_URL".to_owned(), "https://api.example.com".to_owned())]);
    let (outcome, _, _) = build_image(&[("Dockerfile", dockerfile)], &env, Some(&FakeImageBuilder));
    let image = outcome.spec.unwrap().image.unwrap();
    assert_eq!(image.env, [("API_URL".to_owned(), "https://api.example.com".to_owned())]);
    assert_eq!(image.args(), ["/bin/sh", "-c", "node server.js"], "a shell-form CMD runs in sh");
}

#[test]
fn says_a_server_that_cannot_build_images_needs_buildah() {
    let (outcome, _, _) = build_image(&[("Dockerfile", NODE_APP)], &BTreeMap::new(), None);
    let failed = outcome.result.unwrap_err();
    assert!(failed.contains("needs buildah"), "{failed}");
    assert_eq!(outcome.spec.map(|spec| spec.source), Some(ConfigKind::Dockerfile));
}

#[test]
fn refuses_an_image_that_names_nothing_to_run() {
    let (outcome, _, _) =
        build_image(&[("Dockerfile", "FROM scratch\nCOPY . /")], &BTreeMap::new(), Some(&FakeImageBuilder));
    let failed = outcome.result.unwrap_err();
    assert!(failed.contains("give it a CMD or an ENTRYPOINT"), "{failed}");
}

#[test]
fn says_why_an_image_did_not_build() {
    /// A builder whose every build fails as buildah's does, with the end of what it printed.
    struct Refusing(ImageBuildError);
    impl ImageBuilder for Refusing {
        fn build(&self, _: &weft_ports::ImageBuild<'_>) -> Result<ImageConfig, ImageBuildError> {
            Err(self.0.clone())
        }
    }
    let why = |error: ImageBuildError| {
        let files = [("Dockerfile", NODE_APP)];
        build_image(&files, &BTreeMap::new(), Some(&Refusing(error))).0.result.unwrap_err()
    };
    let failed = ImageBuildError::Failed("RUN npm ci: exit status 1".to_owned());
    assert_eq!(why(failed), "the image did not build: RUN npm ci: exit status 1");
    // That it was stopped is said first and last: one place shows only the first line, another only the last.
    let stopped = "the image took longer than 600 seconds to build, and was stopped";
    let late = |said: &str| ImageBuildError::TimedOut { seconds: 600, said: said.to_owned() };
    assert_eq!(why(late("RUN npm ci\nfetching")), format!("{stopped}\nRUN npm ci\nfetching\n{stopped}"));
    assert_eq!(why(late("")), stopped);
}

/// A Dockerfile that `COPY . .` then checks the tree must not see Weft's `.weft-image` (git clone and
/// folder-upload builds share this path). The fake builder fails COPY when that folder is in the context.
#[test]
fn keeps_weft_image_out_of_the_build_context_for_copy_dot() {
    let dockerfile = "FROM scratch\nWORKDIR /app\nCOPY . .\nCMD [\"node\", \"server.js\"]\n";
    let files = [("Dockerfile", dockerfile), ("server.js", "// the app")];
    let (outcome, _, dir) = build_image(&files, &BTreeMap::new(), Some(&FakeImageBuilder));
    assert_eq!(outcome.result, Ok(()), "{:?}", outcome.result);
    assert!(
        dir.path().join(ImageConfig::ROOTFS).join("app/server.js").is_file(),
        "the image filesystem still lands in the revision for the app to run"
    );
    assert!(
        !dir.path().join(ImageConfig::ROOTFS).join("app/.weft-image").exists(),
        "COPY . . must not have packed Weft's own .weft-image into the image"
    );
}
