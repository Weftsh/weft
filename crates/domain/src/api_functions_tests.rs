use super::*;

fn files(paths: &[&str]) -> Vec<String> {
    paths.iter().map(|path| (*path).to_owned()).collect()
}

fn names(found: &Found) -> Vec<&str> {
    found.api.functions.iter().map(|function| function.name.as_str()).collect()
}

#[test]
fn finds_a_node_function_for_each_script_under_api_as_vercel_does() {
    let found = find(&files(&["api/hello.js", "api/users/[id].ts", "api/v1/index.mjs", "api/page.tsx"]));
    let found = found.ok().flatten().expect("functions");
    assert_eq!(names(&found), ["api/v1/index", "api/users/[id]", "api/hello", "api/page"]);
    let files: Vec<&str> = found.api.functions.iter().map(|f| f.file.as_str()).collect();
    assert_eq!(files, ["api/v1/index.mjs", "api/users/[id].ts", "api/hello.js", "api/page.tsx"]);
    assert_eq!(found.api.extensions, ["mjs", "ts", "js", "tsx"]);
    assert!(found.unrun.is_empty());
}

#[test]
fn leaves_out_what_vercel_never_runs_as_a_function() {
    let left = [
        "api/_lib/db.js",
        "api/_helper.ts",
        "api/.hidden.js",
        "api/types.d.ts",
        "api/node_modules/x/index.js",
        "api/data.json",
        "api/README.md",
        "api/main_test.go",
        "api/style.cjs",
        "other/api/hello.js",
        "apis/hello.js",
        "api.js",
    ];
    assert_eq!(find(&files(&left)), Ok(None));
}

#[test]
fn names_functions_in_other_languages_without_running_them() {
    let found = find(&files(&["api/hello.js", "api/py.py", "api/go.go", "api/rb.rb", "api/rs.rs"]));
    let found = found.ok().flatten().expect("functions");
    assert_eq!(names(&found), ["api/hello"]);
    let unrun: Vec<(&str, &str)> =
        found.unrun.iter().map(|(file, runtime)| (file.as_str(), runtime.name())).collect();
    assert_eq!(
        unrun,
        [("api/go.go", "Go"), ("api/py.py", "Python"), ("api/rb.rb", "Ruby"), ("api/rs.rs", "Rust")]
    );
    assert_eq!(found.api.extensions, ["go", "js", "py", "rb", "rs"]);
}

#[test]
fn a_project_with_only_functions_weft_does_not_run_still_has_an_api_folder_of_functions() {
    let found = find(&files(&["api/index.py"])).ok().flatten().expect("a function");
    assert!(found.api.functions.is_empty());
    assert_eq!(found.unrun, [("api/index.py".to_owned(), ApiRuntime::Python)]);
}

#[test]
fn tries_routes_with_more_segments_first_then_fewer_dynamic_ones_at_the_end() {
    let found =
        find(&files(&["api/[id].js", "api/a/[b]/[c].js", "api/a/[b]/c.js", "api/a/b/[c].js", "api/x.js"]));
    let found = found.ok().flatten().expect("functions");
    assert_eq!(names(&found), ["api/a/[b]/c", "api/a/b/[c]", "api/a/[b]/[c]", "api/x", "api/[id]"]);
}

#[test]
fn refuses_two_functions_at_the_same_path_in_vercels_words() {
    let same = find(&files(&["api/user.js", "api/user.ts"]));
    let message = same.err().map(|e| e.to_string()).unwrap_or_default();
    assert!(message.contains("The path \"api/user.js\" has conflicts with \"api/user.ts\""), "{message}");
    let dynamic = find(&files(&["api/[a].js", "api/[b].js"]));
    assert!(matches!(dynamic, Err(ApiConflict::Paths { .. })), "{dynamic:?}");
    let folders = find(&files(&["api/[a]/x.js", "api/[b]/y.js"]));
    assert!(matches!(folders, Err(ApiConflict::Paths { .. })), "{folders:?}");
    let many = find(&files(&["api/[a].js", "api/[b].js", "api/[c].js", "api/[d].js"])).err();
    let many = many.map(|e| e.to_string()).unwrap_or_default();
    assert!(many.contains("with \"api/[b].js\", \"api/[c].js\", and \"api/[d].js\""), "{many}");
}

#[test]
fn refuses_a_path_that_names_a_dynamic_segment_twice() {
    let twice = find(&files(&["api/[id]/[id].js"]));
    assert_eq!(
        twice,
        Err(ApiConflict::Segment { segment: "id".to_owned(), file: "api/[id]/[id].js".to_owned() })
    );
}

#[test]
fn keeps_functions_that_only_look_alike() {
    let fine = files(&["api/users/[id].js", "api/users/me.js", "api/users.js", "api/users/index.js"]);
    let found = find(&fine).ok().flatten().expect("functions");
    assert_eq!(found.api.functions.len(), 4);
}

#[test]
fn hides_the_api_folder_and_the_files_only_the_platform_reads() {
    for hidden in [
        "api/hello.js",
        "/api/_lib/db.js",
        "api",
        "node_modules/x/index.js",
        "package.json",
        "pnpm-lock.yaml",
        "bun.lockb",
        "middleware.ts",
        "README.md",
        ".gitignore",
    ] {
        assert!(platform_file(hidden), "{hidden}");
    }
    for served in ["index.html", "docs/README.md", "public/package.json", "apis/x.js", "readme.md"] {
        assert!(!platform_file(served), "{served}");
    }
}
