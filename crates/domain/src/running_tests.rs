use super::*;
use crate::build_output::BuildOutput;
use crate::deploy_spec::{ConfigKind, Service};

fn service(name: &str, command: &str, kind: ServiceKind) -> Service {
    Service { name: name.to_owned(), command: command.to_owned(), kind }
}

#[test]
fn says_the_router_serves_the_files_of_a_site_with_no_process() {
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    spec.build.output_directory = Some("out".to_owned());
    let running = Running::of(&spec);
    assert_eq!(running.site, Site::Files { directory: Some("out".to_owned()) });
    assert!(running.functions.is_empty() && running.workers.is_empty() && running.crons.is_empty());
}

#[test]
fn says_which_process_answers_and_which_run_beside_it() {
    let mut spec = DeploySpec::empty(ConfigKind::Procfile);
    spec.build.framework = Some("nextjs".to_owned());
    spec.services = vec![
        service("worker", "node worker.js", ServiceKind::Worker),
        service("web", "npm start", ServiceKind::Web),
        service("emails", "node mail.js", ServiceKind::Worker),
    ];
    spec.crons = vec![Cron::path("/api/nightly", "0 3 * * *")];
    let running = Running::of(&spec);
    let server = Site::Server { command: "npm start".to_owned(), framework: Some("nextjs".to_owned()) };
    assert_eq!(running.site, server);
    let workers: Vec<&str> = running.workers.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(workers, ["worker", "emails"], "in the order the file names them, the web process apart");
    assert_eq!(running.crons, spec.crons);
}

#[test]
fn says_a_build_output_serves_with_its_functions() {
    let mut spec = DeploySpec::empty(ConfigKind::BuildOutput);
    spec.output = Some(BuildOutput {
        functions: vec!["fn".to_owned(), "api/hello".to_owned()],
        ..BuildOutput::default()
    });
    let running = Running::of(&spec);
    assert_eq!(
        (running.site, running.functions),
        (Site::Output, vec!["fn".to_owned(), "api/hello".to_owned()])
    );
}

#[test]
fn says_the_router_serves_the_files_of_a_site_whose_functions_are_in_api() {
    let mut spec = DeploySpec::empty(ConfigKind::Detected);
    spec.build.output_directory = Some("dist".to_owned());
    spec.services.push(service("web", crate::API_HOST_COMMAND, ServiceKind::Web));
    let files = ["api/hello.ts".to_owned(), "api/users/[id].js".to_owned()];
    spec.api = crate::api_functions::find(&files).ok().flatten().map(|found| found.api);
    let running = Running::of(&spec);
    assert_eq!(running.site, Site::Files { directory: Some("dist".to_owned()) });
    assert_eq!(running.functions, ["api/users/[id]", "api/hello"]);
}

#[test]
fn says_a_server_runs_with_its_functions_in_api_beside_it() {
    let mut spec = DeploySpec::empty(ConfigKind::Detected);
    spec.services.push(service("web", "node .weft/server-host.mjs index.js", ServiceKind::Web));
    let files = ["api/hello.ts".to_owned()];
    spec.api_in_server = crate::api_functions::find(&files).ok().flatten().map(|found| found.api);
    let running = Running::of(&spec);
    let command = "node .weft/server-host.mjs index.js".to_owned();
    assert_eq!(running.site, Site::Server { command, framework: None });
    assert_eq!(running.functions, ["api/hello"]);
}

#[test]
fn says_a_dockerfile_s_image_runs_whatever_else_the_spec_holds() {
    let mut spec = DeploySpec::empty(ConfigKind::Dockerfile);
    spec.build.dockerfile = Some("Dockerfile".to_owned());
    spec.services = vec![service("web", "node server.js", ServiceKind::Web)];
    assert_eq!(Running::of(&spec).site, Site::Image { dockerfile: "Dockerfile".to_owned() });
}

#[test]
fn holds_what_an_agent_says_to_what_a_deployment_keeps() {
    let long = "x".repeat(1_000);
    let running = Running {
        site: Site::Server { command: long.clone(), framework: None },
        toolchain: None,
        functions: vec![long.clone(); RUNNING_LIST_LIMIT + 5],
        workers: vec![Worker { name: long.clone(), command: long.clone() }],
        crons: vec![Cron::path(long.clone(), long)],
        no_site: false,
    }
    .bounded();
    let Site::Server { command, .. } = &running.site else { panic!("still a server") };
    assert_eq!(command.chars().count(), 300);
    assert_eq!(running.functions.len(), RUNNING_LIST_LIMIT);
    assert!(running.functions.iter().all(|f| f.chars().count() == 300));
    assert_eq!(running.workers[0].command.chars().count(), 300);
    assert_eq!(running.crons[0].schedule.chars().count(), 300);
    assert!(matches!(&running.crons[0].task, crate::CronTask::Path(path) if path.chars().count() == 300));
}

#[test]
fn says_on_the_wire_what_kind_of_site_it_is() {
    let running = Running {
        site: Site::Output,
        toolchain: None,
        functions: Vec::new(),
        workers: Vec::new(),
        crons: Vec::new(),
        no_site: false,
    };
    assert_eq!(serde_json::to_value(&running).unwrap(), serde_json::json!({ "site": { "kind": "output" } }));
    let files = serde_json::json!({ "site": { "kind": "files", "directory": "out" }, "crons": [] });
    let read: Running = serde_json::from_value(files).unwrap();
    assert_eq!(read.site, Site::Files { directory: Some("out".to_owned()) });
}

#[test]
fn says_which_node_its_build_ran_on_and_none_for_an_image() {
    use crate::toolchain::{ManagerTool, ManagerVersion, Toolchain};
    use crate::version_range::Version;
    let ran = Toolchain {
        node: Version::new(22, 11, 0),
        manager: Some(ManagerVersion { tool: ManagerTool::Pnpm, version: Version::new(9, 15, 0) }),
        bun: None,
        program: None,
    };
    let mut spec = DeploySpec::empty(ConfigKind::Detected);
    spec.build.toolchain = Some(ran);
    assert_eq!(Running::of(&spec).toolchain, Some(ran));
    let json = serde_json::to_value(Running::of(&spec)).unwrap();
    let said = serde_json::json!({ "node": "22.11.0", "manager": { "tool": "pnpm", "version": "9.15.0" } });
    assert_eq!(json["toolchain"], said);
    spec.build.dockerfile = Some("Dockerfile".to_owned());
    assert_eq!(Running::of(&spec).toolchain, None, "an image runs on what it holds");
}

#[test]
fn says_when_nothing_of_it_answers_visitors() {
    let mut image = DeploySpec::empty(ConfigKind::Dockerfile);
    image.build.dockerfile = Some("Dockerfile".to_owned());
    image.services = vec![service("worker", "node jobs.js", ServiceKind::Worker)];
    let running = Running::of(&image);
    assert!(running.no_site && running.site == Site::Image { dockerfile: "Dockerfile".to_owned() });
    let said = serde_json::to_value(&running).unwrap();
    assert_eq!(said.get("no_site"), Some(&serde_json::Value::Bool(true)));
    assert_eq!(serde_json::from_value::<Running>(said).unwrap(), running);

    let site = Running::of(&DeploySpec::empty(ConfigKind::Detected));
    assert!(
        !site.no_site && serde_json::to_value(&site).unwrap().get("no_site").is_none(),
        "left out for a site"
    );
}
