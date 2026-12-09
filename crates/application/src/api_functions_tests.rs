use std::time::Duration;

use weft_adapter_fakes::MemoryFiles;
use weft_domain::{FunctionRule, ManagerAsk, ManagerTool, ToolchainAsk};

use super::*;

fn found(files: &[(&str, &str)], spec: DeploySpec) -> (Result<(), String>, DeploySpec) {
    let mut spec = spec;
    let result = find_api(&MemoryFiles::new(files), &mut spec);
    (result, spec)
}

fn detected(files: &[(&str, &str)]) -> (Result<(), String>, DeploySpec) {
    found(files, DeploySpec::empty(ConfigKind::Detected))
}

fn names(spec: &DeploySpec) -> Vec<&str> {
    spec.api.iter().flat_map(|api| &api.functions).map(|function| function.name.as_str()).collect()
}

fn warned(spec: &DeploySpec) -> Vec<(&str, &str)> {
    spec.warnings.iter().map(|warning| (warning.file.as_str(), warning.key.as_str())).collect()
}

#[test]
fn runs_the_node_functions_in_api_in_the_function_host_on_the_newest_node() {
    let (result, spec) = detected(&[
        ("index.html", "<h1>hi</h1>"),
        ("api/hello.js", "export default (req, res) => res.send('hi')"),
        ("api/users/[id].ts", "export default () => {}"),
        ("api/_lib/db.js", "export const db = {}"),
    ]);
    assert_eq!(result, Ok(()));
    assert_eq!(names(&spec), ["api/users/[id]", "api/hello"], "the deepest first, as Vercel tries them");
    let web = spec.web().map(|service| service.command.as_str());
    assert_eq!(web, Some(API_HOST_COMMAND), "the function host answers what the files do not");
    assert_eq!(
        spec.build.toolchain_ask,
        Some(ToolchainAsk::default()),
        "a folder with no package.json runs on Node"
    );
    assert!(spec.warnings.is_empty(), "{:?}", spec.warnings);
}

#[test]
fn names_a_function_in_another_language_and_runs_nothing_for_it() {
    let (result, spec) = detected(&[("index.html", "hi"), ("api/hello.py", "def handler(): pass")]);
    assert_eq!(result, Ok(()));
    assert_eq!(names(&spec), Vec::<&str>::new());
    assert_eq!(spec.api.as_ref().map(|api| api.extensions.clone()), Some(vec!["py".to_owned()]));
    assert!(spec.web().is_none(), "nothing runs for a Python function");
    assert_eq!(spec.build.toolchain_ask, None);
    assert_eq!(warned(&spec), [("api/hello.py", "(whole file)")]);
    assert!(spec.warnings.iter().all(|warning| warning.message.contains("a Python function")));
}

#[test]
fn fails_the_deploy_for_two_functions_at_one_path_as_vercel_does() {
    let (result, _) = detected(&[("api/user.js", ""), ("api/user.ts", "")]);
    let error = result.unwrap_err();
    assert!(error.starts_with("Two or more files have conflicting paths or names."), "{error}");
    assert!(error.contains(r#"The path "api/user.js" has conflicts with "api/user.ts"."#), "{error}");
}

#[test]
fn weighs_every_file_in_api_against_a_function_s_path_and_leaves_node_modules_out() {
    let (result, _) = detected(&[("api/user.js", ""), ("api/user.json", "{}")]);
    assert!(result.unwrap_err().contains(r#""api/user.json""#), "a data file at a function's path collides");
    let (result, spec) = detected(&[("api/user.js", ""), ("api/node_modules/user/index.js", "")]);
    assert_eq!(result, Ok(()));
    assert_eq!(names(&spec), ["api/user"]);
}

#[test]
fn leaves_api_to_an_app_that_runs_its_own_server_and_says_its_functions_are_not_run() {
    let mut spec = DeploySpec::empty(ConfigKind::Detected);
    let server =
        Service { name: "web".to_owned(), command: "node server.js".to_owned(), kind: ServiceKind::Web };
    spec.services.push(server.clone());
    spec.build.framework = Some("express".to_owned());
    let (result, spec) = found(&[("server.js", ""), ("api/hello.js", "")], spec);
    assert_eq!(result, Ok(()));
    assert_eq!((spec.api.as_ref(), spec.services.as_slice()), (None, [server].as_slice()));
    assert_eq!(warned(&spec), [("api/", "(whole folder)")]);
}

#[test]
fn runs_the_functions_beside_a_server_made_for_vercel_in_its_own_process_on_node_or_bun() {
    for (command, bun) in
        [("node .weft/server-host.mjs index.js", None), ("bun .weft/server-host.mjs src/index.ts", Some(1))]
    {
        let mut spec = DeploySpec::empty(ConfigKind::Vercel);
        let server = Service { name: "web".to_owned(), command: command.to_owned(), kind: ServiceKind::Web };
        spec.services.push(server.clone());
        spec.build.framework = Some("express".to_owned());
        spec.build.bun = bun;
        spec.functions = vec![
            FunctionRule { pattern: "api/slow.ts".to_owned(), timeout: Some(Duration::from_secs(60)) },
            FunctionRule { pattern: "index.js".to_owned(), timeout: Some(Duration::from_secs(30)) },
        ];
        let (result, spec) = found(&[("index.js", ""), ("api/slow.ts", ""), ("api/hello.js", "")], spec);
        assert_eq!(result, Ok(()));
        assert_eq!((spec.api.as_ref(), spec.services.as_slice()), (None, [server].as_slice()), "{command}");
        let beside = spec.api_in_server.as_ref().expect("the functions run beside the server");
        let names: Vec<&str> = beside.functions.iter().map(|function| function.name.as_str()).collect();
        assert_eq!(names, ["api/hello", "api/slow"]);
        assert_eq!(beside.time_limits.get("api/slow"), Some(&60));
        assert_eq!(
            warned(&spec),
            [("vercel.json", "functions.index.js")],
            "no word on Bun: they run in its process"
        );
        assert!(spec.warnings[0].message.contains("the server runs as a process"));
    }
}

#[test]
fn loads_the_functions_into_a_frameworks_own_node_server_and_leaves_the_rest_of_api_to_nextjs() {
    for (framework, command) in [
        ("nextjs", "npm run start"),
        ("nuxtjs", "node .output/server/index.mjs"),
        ("nitro", "node .output/server/index.mjs"),
        ("sveltekit", "node build"),
        ("astro", "node ./dist/server/entry.mjs"),
    ] {
        let mut spec = DeploySpec::empty(ConfigKind::Detected);
        let server = Service { name: "web".to_owned(), command: command.to_owned(), kind: ServiceKind::Web };
        spec.services.push(server.clone());
        spec.build.framework = Some(framework.to_owned());
        let (result, spec) = found(&[("api/hello.js", ""), ("api/users/[id].ts", "")], spec);
        assert_eq!(result, Ok(()));
        assert_eq!((spec.api.as_ref(), spec.services.as_slice()), (None, [server].as_slice()), "{framework}");
        assert!(spec.preloads_functions() && !spec.hosted_server(), "{framework}");
        let beside = spec.api_in_server.as_ref().expect("the functions run beside the server");
        assert_eq!(beside.functions.len(), 2);
        assert_eq!(beside.rest_to_app, framework == "nextjs", "Vercel's 404 under /api is for {framework}");
        assert!(spec.warnings.is_empty(), "{framework}: {:?}", spec.warnings);
    }
    // Built as files, their functions run in the function host, as any site's do.
    let mut spec = DeploySpec::empty(ConfigKind::Detected);
    spec.build.framework = Some("sveltekit".to_owned());
    let (result, spec) = found(&[("api/hello.js", "")], spec);
    assert_eq!(result, Ok(()));
    assert_eq!(spec.web().map(|web| web.command.as_str()), Some(API_HOST_COMMAND));
    assert!(spec.api.is_some() && spec.api_in_server.is_none() && !spec.preloads_functions());
}

#[test]
fn leaves_api_alone_where_the_framework_serves_it_or_the_app_says_how_it_runs() {
    let framework = |id: &str| {
        let mut spec = DeploySpec::empty(ConfigKind::Detected);
        spec.build.framework = Some(id.to_owned());
        spec
    };
    let procfile = DeploySpec::empty(ConfigKind::Procfile);
    for spec in
        [framework("remix"), framework("hydrogen"), procfile, DeploySpec::empty(ConfigKind::Dockerfile)]
    {
        let (result, spec) = found(&[("api/hello.js", "")], spec);
        assert_eq!((result, spec.api, spec.warnings.len()), (Ok(()), None, 0));
    }
}

#[test]
fn finds_nothing_in_a_project_with_no_functions() {
    let (result, spec) = detected(&[("index.html", ""), ("api/README.md", ""), ("api/.env.js", "")]);
    assert_eq!((result, spec.api, spec.services.len()), (Ok(()), None, 0));
}

#[test]
fn gives_each_function_the_time_limit_vercel_json_names_its_file_with() {
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    spec.functions = vec![
        FunctionRule { pattern: "api/slow.ts".to_owned(), timeout: Some(Duration::from_secs(60)) },
        FunctionRule { pattern: "api/*.go".to_owned(), timeout: None },
        FunctionRule { pattern: "lib/*.js".to_owned(), timeout: Some(Duration::from_secs(5)) },
    ];
    let (result, spec) = found(&[("api/slow.ts", ""), ("api/fast.js", "")], spec);
    assert_eq!(result, Ok(()));
    let limits = spec.api.as_ref().map(|api| api.time_limits.clone()).unwrap_or_default();
    assert_eq!(limits.into_iter().collect::<Vec<_>>(), [("api/slow".to_owned(), 60)]);
    assert_eq!(warned(&spec), [("vercel.json", "functions.lib/*.js")]);
}

#[test]
fn runs_the_functions_on_bun_fetched_beside_the_package_manager_where_the_project_asks() {
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    spec.build.bun = Some(1);
    let (result, spec) = found(&[("api/hello.ts", "")], spec);
    assert_eq!(result, Ok(()));
    let web = spec.web().map(|web| web.command.as_str());
    assert_eq!(web, Some(weft_domain::API_HOST_BUN_COMMAND));
    let bun = spec.build.toolchain_ask.as_ref().and_then(|ask| ask.bun.clone());
    assert_eq!(bun, Some(ManagerAsk::latest(ManagerTool::Bun)));
    assert_eq!((spec.build.bun, warned(&spec)), (Some(1), Vec::new()), "no word: they run on Bun");
}

#[test]
fn says_bun_runs_nothing_where_the_project_asks_for_it_and_serves_only_files() {
    for (engines, file, key) in [(false, "vercel.json", "bunVersion"), (true, "package.json", "engines.bun")]
    {
        let mut spec = DeploySpec::empty(ConfigKind::Vercel);
        spec.build.bun = Some(1);
        spec.build.bun_from_engines = engines;
        let (_, spec) = found(&[("index.html", "")], spec);
        assert_eq!(warned(&spec), [(file, key)]);
        assert!(
            spec.warnings[0].message.contains("this app serves its files"),
            "{}",
            spec.warnings[0].message
        );
        assert_eq!((spec.build.bun, spec.build.bun_from_engines), (None, false));
    }
}

/// A folder of `count` data files beside one function, listed without holding them.
struct Many(usize);

impl RepoFiles for Many {
    fn read(&self, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn exists(&self, _: &str) -> bool {
        true
    }

    fn list(&self, dir: &str) -> Vec<String> {
        match dir {
            "api" => vec!["data".to_owned(), "hello.js".to_owned()],
            "api/data" => (0..self.0).map(|n| format!("{n}.json")).collect(),
            _ => Vec::new(),
        }
    }
}

#[test]
fn refuses_more_files_in_api_than_a_build_reads() {
    let find = |count| find_api(&Many(count), &mut DeploySpec::empty(ConfigKind::Detected));
    assert_eq!(find(MOST_FILES - 1), Ok(()));
    assert_eq!(
        find(MOST_FILES),
        Err(format!("api/ holds more than {MOST_FILES} files, more than a build reads there"))
    );
}
