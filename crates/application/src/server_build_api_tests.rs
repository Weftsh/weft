//! A project's functions in `api/` (decision 0135): found before it builds, run by the function host as its web
//! process on the Node it asks for, or the newest LTS release where it asks for none.

use weft_domain::API_HOST_COMMAND;

use super::runtime::{build, toolchains};
use super::*;

fn functions(spec: &DeploySpec) -> Vec<&str> {
    spec.api.iter().flat_map(|api| &api.functions).map(|function| function.name.as_str()).collect()
}

#[test]
fn runs_a_folder_s_functions_on_the_newest_node_with_nothing_to_build() {
    let files =
        [("index.html", "<h1>hi</h1>"), ("api/hello.js", "export default (req, res) => res.send('hi')")];
    let (outcome, handed, said) = build(&files, &toolchains(), None);
    assert_eq!(outcome.result, Ok(()));
    let spec = outcome.spec.unwrap();
    assert_eq!(functions(&spec), ["api/hello"]);
    assert_eq!(spec.web().map(|web| web.command.as_str()), Some(API_HOST_COMMAND));
    assert_eq!(spec.build.toolchain.map(|ran| ran.to_string()).as_deref(), Some("Node 22.11.0 with npm"));
    assert_eq!(said, ["Node 22.11.0, fetched from nodejs.org"]);
    assert!(handed.is_empty(), "nothing to install or build: {handed:?}");
}

#[test]
fn builds_a_site_and_runs_its_functions_beside_the_files_it_built() {
    let package = r#"{"scripts": {"build": "vite build"}, "devDependencies": {"vite": "6"}}"#;
    let files =
        [("package.json", package), ("index.html", ""), ("api/users/[id].ts", "export default () => {}")];
    let (outcome, handed, _) = build(&files, &toolchains(), None);
    assert_eq!(outcome.result, Ok(()));
    let spec = outcome.spec.unwrap();
    assert_eq!(handed.len(), 2, "the install and the build ran");
    assert_eq!(spec.build.output_directory.as_deref(), Some("dist"));
    assert_eq!(functions(&spec), ["api/users/[id]"]);
    assert_eq!(spec.web().map(|web| web.command.as_str()), Some(API_HOST_COMMAND));
}

#[test]
fn gives_a_function_vercel_json_s_time_limit_and_no_word_about_a_build_output() {
    let config = r#"{"functions": {"api/hello.js": {"maxDuration": 30}}}"#;
    let (outcome, _, _) = build(&[("vercel.json", config), ("api/hello.js", "")], &toolchains(), None);
    let spec = outcome.spec.unwrap();
    assert!(spec.warnings.is_empty(), "{:?}", spec.warnings);
    let limits = spec.api.map(|api| api.time_limits).unwrap_or_default();
    assert_eq!(limits.get("api/hello"), Some(&30));
}

#[test]
fn fails_a_build_whose_functions_answer_one_path_and_runs_nothing() {
    let files = [("api/user.js", ""), ("api/user.ts", "")];
    let (outcome, handed, said) = build(&files, &toolchains(), None);
    let why = outcome.result.unwrap_err();
    assert!(why.starts_with("Two or more files have conflicting paths or names."), "{why}");
    assert!(handed.is_empty() && said.is_empty(), "{handed:?} {said:?}");
}
