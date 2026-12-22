use proptest::prelude::*;

use super::*;
use crate::deploy_spec::{Cron, Service, ServiceKind};

fn process(name: &str, kind: ServiceKind) -> Service {
    Service { name: name.to_owned(), command: format!("node {name}.js"), kind }
}

fn worker() -> Service {
    process("worker", ServiceKind::Worker)
}

fn with_output(mut spec: DeploySpec, folder: &str) -> DeploySpec {
    spec.build.output_directory = Some(folder.into());
    spec
}

#[test]
fn serves_the_checkout_of_a_repository_that_is_only_files() {
    for source in [ConfigKind::Detected, ConfigKind::Vercel, ConfigKind::Platform] {
        let mut site = DeploySpec::empty(source);
        assert_eq!(site.serves(), Serves::Checkout, "{source:?}");
        site.crons = vec![Cron::path("/api/nightly", "0 3 * * *")];
        assert_eq!(site.serves(), Serves::Checkout, "{source:?}: a schedule runs nothing of its own");
        site.services = vec![worker()];
        assert_eq!(site.serves(), Serves::Nothing, "{source:?}: a worker's source is no website");
        assert_eq!(with_output(site, ".").serves(), Serves::Checkout, "{source:?}: unless it says it is one");
    }
}

/// platform.json's `command` cron runs the repository's own program: a repository of nothing else is its source.
#[test]
fn serves_nothing_for_a_repository_that_only_runs_a_command_on_a_schedule() {
    for source in [ConfigKind::Platform, ConfigKind::Vercel, ConfigKind::Detected] {
        let mut nightly = DeploySpec::empty(source);
        nightly.crons = vec![Cron::path("/", "0 4 * * *"), Cron::command("node nightly.js", "0 3 * * *")];
        assert_eq!(nightly.serves(), Serves::Nothing, "{source:?}");
        assert_eq!(
            with_output(nightly.clone(), ".").serves(),
            Serves::Checkout,
            "{source:?}: it says it is one"
        );
        assert_eq!(with_output(nightly, "public").serves(), Serves::Output("public"), "{source:?}");
    }
}

#[test]
fn serves_nothing_for_a_worker_and_for_a_file_that_only_says_what_to_run() {
    let mut image = DeploySpec::empty(ConfigKind::Dockerfile);
    image.build.dockerfile = Some("Dockerfile".to_owned());
    image.services = vec![worker()];
    assert_eq!(image.serves(), Serves::Nothing, "decision 0206");
    assert_eq!(with_output(image, ".").serves(), Serves::Nothing, "an image's filesystem is in its checkout");
    let mut procfile = DeploySpec::empty(ConfigKind::Procfile);
    procfile.crons = vec![Cron::command("python nightly.py", "0 3 * * *")];
    assert_eq!(procfile.serves(), Serves::Nothing);
    procfile.services = vec![worker(), process("web", ServiceKind::Web)];
    assert_eq!(procfile.serves(), Serves::App);
}

#[test]
fn serves_an_output_directory_alone_and_never_the_checkout_in_its_place() {
    let site = DeploySpec::empty(ConfigKind::Vercel);
    assert_eq!(with_output(site.clone(), "./dist/").serves(), Serves::Output("dist"));
    assert_eq!(with_output(site.clone(), "../dist").serves(), Serves::Nothing);
    let mut app = site;
    app.services = vec![process("web", ServiceKind::Web)];
    assert_eq!(
        with_output(app.clone(), "public").serves(),
        Serves::Output("public"),
        "its files, then the app"
    );
    assert_eq!(with_output(app.clone(), "../dist").serves(), Serves::App);
    assert_eq!(with_output(app, ".").serves(), Serves::App, "an app's own folder is its source");
}

#[test]
fn serves_the_files_beside_functions_in_api() {
    let mut site = DeploySpec::empty(ConfigKind::Detected);
    site.services = vec![process("web", ServiceKind::Web)];
    let found = crate::api_functions::find(&["api/hello.ts".to_owned()]).ok().flatten();
    site.api = found.map(|found| found.api);
    assert_eq!(site.serves(), Serves::CheckoutWithFunctions);
    assert_eq!(with_output(site, "public").serves(), Serves::Output("public"));
}

fn kinds() -> impl Strategy<Value = ConfigKind> {
    prop::sample::select(vec![
        ConfigKind::BuildOutput,
        ConfigKind::Platform,
        ConfigKind::Vercel,
        ConfigKind::Procfile,
        ConfigKind::Dockerfile,
        ConfigKind::Detected,
    ])
}

proptest! {
    #[test]
    fn a_deploy_that_runs_something_never_serves_its_checkout_unless_it_names_it(
        source in kinds(),
        processes in prop::collection::vec(prop::sample::select(vec![ServiceKind::Web, ServiceKind::Worker]), 0..3),
        folder in prop::option::of(prop::sample::select(vec!["dist", "./dist", ".", "", "../x", "/", ".git"])),
        dockerfile in any::<bool>(),
        nightly in any::<bool>(),
    ) {
        let mut spec = DeploySpec::empty(source);
        spec.services = processes.iter().map(|kind| process("p", *kind)).collect();
        spec.build.output_directory = folder.map(Into::into);
        spec.build.dockerfile = dockerfile.then(|| "Dockerfile".to_owned());
        spec.crons = nightly.then(|| Cron::command("node nightly.js", "0 3 * * *")).into_iter().collect();
        let named = spec.build.output_directory.as_ref().is_some_and(|folder| folder.place() == Place::Project);
        let runs = nightly || !processes.is_empty() || matches!(source, ConfigKind::Procfile | ConfigKind::Dockerfile);
        match spec.serves() {
            Serves::Checkout => prop_assert!(!dockerfile && spec.web().is_none() && (named || !runs)),
            Serves::App => prop_assert!(spec.web().is_some()),
            Serves::Nothing => prop_assert!(spec.web().is_none()),
            Serves::Output(folder) => prop_assert_eq!(folder, "dist"),
            Serves::CheckoutWithFunctions => prop_assert!(false, "it has no functions in api/"),
        }
    }
}
