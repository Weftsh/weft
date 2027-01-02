use std::cell::RefCell;
use std::path::Path;

use weft_domain::{ConfigKind, DeploySpec, Service, ServiceKind};
use weft_testkit::TempDir;

use super::put;

const ID: &str = "of57t";

fn page(body: &str) -> String {
    format!("<!doctype html>\n<html>\n<head>\n<title>t</title>\n</head>\n<body>{body}</body>\n</html>\n")
}

fn write(dir: &Path, path: &str, contents: &str) {
    let path = dir.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

fn read(dir: &Path, path: &str) -> String {
    std::fs::read_to_string(dir.join(path)).unwrap()
}

fn said() -> (std::rc::Rc<RefCell<Vec<String>>>, impl Fn(&str)) {
    let lines = std::rc::Rc::new(RefCell::new(Vec::new()));
    let held = std::rc::Rc::clone(&lines);
    (lines, move |text: &str| held.borrow_mut().push(text.to_owned()))
}

#[test]
fn puts_the_pixel_in_the_output_folder_a_build_names_and_nowhere_else() {
    let work = TempDir::new("weft-agent-pixel-output");
    write(work.path(), "dist/index.html", &page("home"));
    write(work.path(), "dist/guide/index.html", &page("guide"));
    write(work.path(), "index.html", &page("the source, never served"));
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    spec.build.output_directory = Some("dist".into());
    let (lines, say) = said();
    put(&spec, work.path(), ID, &say).unwrap();
    for path in ["dist/index.html", "dist/guide/index.html"] {
        assert_eq!(read(work.path(), path).matches("twq('config','of57t')").count(), 1, "{path}");
    }
    assert!(!read(work.path(), "index.html").contains("twq("), "the checkout is not the output");
    let lines = lines.borrow();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("in 2 of the build's pages"), "{lines:?}");
    assert!(!lines[0].contains(ID), "the log is never told the ID: {lines:?}");
}

#[test]
fn puts_the_pixel_in_a_site_that_is_only_files_saving_what_is_never_served() {
    let work = TempDir::new("weft-agent-pixel-checkout");
    write(work.path(), "index.html", &page("home"));
    write(work.path(), "node_modules/a-package/page.html", &page("a dependency's"));
    write(work.path(), ".weft/host.html", &page("the platform's own"));
    let spec = DeploySpec::empty(ConfigKind::Detected);
    let (lines, say) = said();
    put(&spec, work.path(), ID, &say).unwrap();
    assert_eq!(read(work.path(), "index.html").matches("twq('config'").count(), 1);
    assert!(!read(work.path(), "node_modules/a-package/page.html").contains("twq("));
    assert!(!read(work.path(), ".weft/host.html").contains("twq("));
    assert!(lines.borrow()[0].contains("in 1 of the build's pages"), "{:?}", lines.borrow());
}

#[test]
fn an_app_whose_pages_a_process_renders_gets_no_pixel() {
    let work = TempDir::new("weft-agent-pixel-app");
    write(work.path(), "index.html", &page("a template, not a page"));
    let mut spec = DeploySpec::empty(ConfigKind::Procfile);
    spec.services.push(Service {
        name: "web".to_owned(),
        command: "node server.js".to_owned(),
        kind: ServiceKind::Web,
    });
    let (lines, say) = said();
    put(&spec, work.path(), ID, &say).unwrap();
    assert!(!read(work.path(), "index.html").contains("twq("));
    assert!(lines.borrow().is_empty(), "nothing was done, so nothing is said");
}

#[test]
fn an_empty_value_asks_for_nothing_and_a_foreign_one_fails_the_build() {
    let work = TempDir::new("weft-agent-pixel-values");
    write(work.path(), "index.html", &page("home"));
    let spec = DeploySpec::empty(ConfigKind::Detected);
    let (_, say) = said();
    put(&spec, work.path(), "", &say).unwrap();
    put(&spec, work.path(), "  ", &say).unwrap();
    assert!(!read(work.path(), "index.html").contains("twq("));
    let refused = put(&spec, work.path(), "not an id'; DROP", &say).unwrap_err();
    assert!(refused.contains("WEFT_X_PIXEL_ID"), "{refused}");
    assert!(!refused.contains("DROP"), "the value itself is not in the refusal: {refused}");
    assert!(!read(work.path(), "index.html").contains("twq("), "nothing was put in");
}

/// A site of nothing but files, as a fixture repository holds it.
const SITE: [(&str, &str); 3] = [
    (
        "index.html",
        "<!doctype html>\n<html>\n<head>\n<title>home</title>\n</head>\n<body>home</body>\n</html>\n",
    ),
    (
        "guide/index.html",
        "<!doctype html>\n<html>\n<head>\n<title>guide</title>\n</head>\n<body>guide</body>\n</html>\n",
    ),
    ("notes.txt", "not a page\n"),
];

fn site_job(marks: &str) -> weft_contracts::AssignedJob {
    let work = format!(
        r#"{{"kind": "build", "project": "prj_1", "revision": "rev_2", "repo": "acme/shop", "branch": "main"{marks}}}"#
    );
    weft_contracts::AssignedJob {
        id: "job_1".to_owned(),
        work: serde_json::from_str(&work).unwrap(),
        lease_seconds: 60,
    }
}

/// Builds the fixture site through the agent's own build path and returns what its pages hold afterwards,
/// and the build's log.
fn build_site(job: &weft_contracts::AssignedJob) -> (TempDir, std::path::PathBuf) {
    let data = TempDir::new("weft-agent-pixel-build");
    let mut agent =
        crate::tests::stranded(&data, std::sync::Arc::new(weft_adapter_fakes::MemoryRuntime::default()));
    agent.source = Box::new(weft_adapter_fakes::FixtureSource::new("acme/shop", &SITE));
    let workdir = data.path().join("builds/prj_1/rev_2");
    std::fs::create_dir_all(&workdir).unwrap();
    let log = data.path().join("log");
    let spec = agent.build_here(job, &workdir, &log, &mut crate::work::Worked::default());
    assert!(spec.unwrap().is_some(), "the site builds");
    (data, workdir)
}

#[test]
fn a_build_with_the_variable_leaves_the_pixel_in_every_page_once() {
    let (_data, workdir) = build_site(&site_job(r#", "env": {"WEFT_X_PIXEL_ID": "of57t"}"#));
    for path in ["index.html", "guide/index.html"] {
        let put = read(&workdir, path);
        assert_eq!(put.matches("twq('config','of57t')").count(), 1, "{path}: {put}");
        assert!(put.find("twq('config'").unwrap() < put.find("</head>").unwrap(), "{path}: {put}");
    }
    assert_eq!(read(&workdir, "notes.txt"), "not a page\n");
    let log = std::fs::read_to_string(_data.path().join("log")).unwrap();
    assert!(log.contains("the X pixel is in 2 of the build's pages"), "{log}");
    assert!(!log.contains("of57t"), "the build's log is never told the ID: {log}");
}

#[test]
fn a_build_without_the_variable_leaves_the_site_as_it_was() {
    let (_data, workdir) = build_site(&site_job(""));
    for (path, contents) in SITE {
        assert_eq!(read(&workdir, path), contents, "{path}");
    }
}

/// The agent's path and the workflow's own step (`cargo xtask pixel`) are one implementation
/// (`weft_os::pixel::inject`): over the same pages, each leaves the same bytes.
#[test]
fn leaves_the_same_pages_as_the_shared_step_leaves() {
    let by_agent = TempDir::new("weft-agent-pixel-by-agent");
    let by_step = TempDir::new("weft-agent-pixel-by-step");
    for dir in [by_agent.path(), by_step.path()] {
        write(dir, "index.html", &page("home"));
        write(dir, "guide/index.html", &page("guide"));
        write(dir, "bare.html", "<html><body>bare</body></html>");
    }
    let spec = DeploySpec::empty(ConfigKind::Detected);
    let (_, say) = said();
    put(&spec, by_agent.path(), ID, &say).unwrap();
    weft_os::pixel::inject(by_step.path(), ID, &weft_domain::never_served).unwrap();
    for path in ["index.html", "guide/index.html", "bare.html"] {
        assert_eq!(read(by_agent.path(), path), read(by_step.path(), path), "{path}");
    }
}
