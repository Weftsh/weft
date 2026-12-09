//! A deploy whose functions are in `api/` (decision 0135): the checkout's files first, then each function at its own
//! path, run by the host the agent writes beside the build and named in a header no visitor can set; and never the
//! source of a function, `api/` or the files only the platform reads.

use axum::http::StatusCode;
use serde_json::json;
use weft_domain::{
    API_HOST_COMMAND, ApiFunction, ApiFunctions, Conditions, ConfigKind, DeploySpec, Rewrite, Service,
    ServiceKind,
};
use weft_testkit::TempDir;

use super::output_tests::{function_host, send};

fn spec() -> DeploySpec {
    let mut spec = DeploySpec::empty(ConfigKind::Detected);
    let host =
        Service { name: "web".to_owned(), command: API_HOST_COMMAND.to_owned(), kind: ServiceKind::Web };
    spec.services.push(host);
    let function = |name: &str, file: &str| ApiFunction { name: name.to_owned(), file: file.to_owned() };
    spec.api = Some(ApiFunctions {
        functions: vec![
            function("api/users/[id]", "api/users/[id].ts"),
            function("api/hello", "api/hello.js"),
        ],
        extensions: vec!["ts".to_owned(), "js".to_owned()],
        ..ApiFunctions::default()
    });
    spec
}

/// A server's data folder with one checkout deployed as `spec` says, its function host at `upstream`.
fn data(upstream: &str, spec: &DeploySpec) -> TempDir {
    let dir = TempDir::new("router-api");
    let routes = json!({"routes": [
        {"host": "kit.weft.test", "project": "prj_1", "revision": "rev_1", "environment": "production"}
    ]});
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
    let checkout = dir.path().join("builds/prj_1/rev_1");
    for (path, text) in [
        ("index.html", "<h1>Home</h1>"),
        ("404.html", "<h1>Lost</h1>"),
        ("api/hello.js", "export default (req, res) => res.send(process.env.SECRET)"),
        ("api/users/[id].ts", "export default () => {}"),
        ("package.json", "{}"),
        (".weft/api-functions.json", "{}"),
        (".weft/function-host.mjs", "host"),
    ] {
        let file = checkout.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    std::fs::write(dir.path().join("builds/prj_1/rev_1.deploy.json"), serde_json::to_string(spec).unwrap())
        .unwrap();
    let upstreams = json!({"upstreams": {"prj_1/rev_1": upstream}});
    std::fs::write(dir.path().join("upstreams.json"), upstreams.to_string()).unwrap();
    dir
}

#[tokio::test]
async fn calls_each_function_at_its_path_and_serves_the_checkout_s_files_first() {
    let dir = data(&function_host().await, &spec());
    assert_eq!(send(&dir, "GET", "/", None).await.2, "<h1>Home</h1>");
    assert_eq!(send(&dir, "GET", "/api/hello", None).await.2, "GET /api/hello from api/hello");
    assert_eq!(send(&dir, "POST", "/api/hello/", None).await.2, "POST /api/hello/ from api/hello");
    let user = send(&dir, "GET", "/api/users/42?tab=x", None).await.2;
    assert_eq!(
        user, "GET /api/users/42?tab=x&id=42 from api/users/[id]",
        "a dynamic segment joins the query"
    );
}

#[tokio::test]
async fn never_serves_a_function_s_source_or_what_only_the_platform_reads() {
    let dir = data(&function_host().await, &spec());
    // `/api/hello.js` is the function, as on Vercel, never its file.
    assert_eq!(send(&dir, "GET", "/api/hello.js", None).await.2, "GET /api/hello.js from api/hello");
    let named = send(&dir, "GET", "/api/users/%5Bid%5D.ts", None).await.2;
    assert_eq!(
        named, "GET /api/users/%5Bid%5D.ts?id=%5Bid%5D from api/users/[id]",
        "the function, that its id"
    );
    for path in ["/package.json", "/.weft/api-functions.json", "/.weft/function-host.mjs"] {
        let (status, _, body) = send(&dir, "GET", path, None).await;
        assert_eq!((status, body.as_str()), (StatusCode::NOT_FOUND, "<h1>Lost</h1>"), "{path}");
    }
}

#[tokio::test]
async fn answers_404_under_api_where_no_function_is_and_405_to_a_post_to_a_file() {
    let dir = data(&function_host().await, &spec());
    let (status, _, body) = send(&dir, "GET", "/api/nothing", None).await;
    assert_eq!(
        (status, body.as_str()),
        (StatusCode::NOT_FOUND, "Not found.\n"),
        "Vercel's 404, not the build's page"
    );
    let (status, _, body) = send(&dir, "GET", "/elsewhere", None).await;
    assert_eq!((status, body.as_str()), (StatusCode::NOT_FOUND, "<h1>Lost</h1>"), "never the function host");
    assert_eq!(send(&dir, "POST", "/index.html", None).await.0, StatusCode::METHOD_NOT_ALLOWED);
}

#[tokio::test]
async fn never_lets_a_visitor_name_a_function_to_the_host() {
    let dir = data(&function_host().await, &spec());
    let named = send(&dir, "GET", "/api/hello", Some("api/users/[id]")).await.2;
    assert_eq!(named, "GET /api/hello from api/hello");
    assert_eq!(send(&dir, "GET", "/elsewhere", Some("api/hello")).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn calls_a_function_a_rewrite_sends_to_with_the_values_the_rewrite_gives() {
    let mut spec = spec();
    let rewrite = Rewrite {
        env: Vec::new(),
        source: "/u/:id".to_owned(),
        destination: "/api/users/:id?from=u".to_owned(),
        when: Conditions::default(),
    };
    spec.rewrites.push(rewrite);
    let dir = data(&function_host().await, &spec);
    assert_eq!(send(&dir, "GET", "/u/7", None).await.2, "GET /u/7?from=u&id=7 from api/users/[id]");
}
