use weft_adapter_fakes::MemoryFiles;
use weft_domain::{BuildHook, Preset};
use weft_ports::{ConfigError, FrameworkDetector};

use super::*;
use crate::PackageJson;

fn detect(gatsby: &str) -> Preset {
    let package = format!("{{\"dependencies\":{{\"gatsby\":\"{gatsby}\",\"react\":\"^18\"}}}}");
    PackageJson.detect(&MemoryFiles::new(&[("package.json", &package)]), None).unwrap().expect("package.json")
}

#[test]
fn hooks_into_the_build_of_gatsby_4_or_later_as_vercel_puts_its_plugin() {
    for (version, hooked) in [
        ("^5.13.0", true),
        ("4.0.0", true),
        ("npm:gatsby@5", true),
        ("~3.14.0", false),
        (">=3 <6", false),
        ("latest", false),
        ("*", false),
    ] {
        let hook = detect(version).build.hook;
        assert_eq!(hook, hooked.then_some(BuildHook::Gatsby), "{version}");
    }
    let next = "{\"dependencies\":{\"next\":\"15.0.0\",\"gatsby-plugin-x\":\"5.0.0\"}}";
    let found = PackageJson.detect(&MemoryFiles::new(&[("package.json", next)]), None).unwrap();
    assert_eq!(found.and_then(|preset| preset.build.hook), None);
}

#[test]
fn wraps_the_gatsby_node_gatsby_reads_so_its_own_on_post_build_runs_first() {
    let js = gatsby_node(Some("gatsby-node.js"));
    let moved = Some(("gatsby-node.js".to_owned(), "gatsby-node.js.__weft_backup__.js".to_owned()));
    assert_eq!(js.moved, moved);
    assert_eq!(js.file, "gatsby-node.js");
    assert!(js.contents.contains("require('./gatsby-node.js.__weft_backup__.js')"), "{}", js.contents);
    let (own, weft) = (js.contents.find("await origOnPostBuild"), js.contents.find("await weft.onPostBuild"));
    assert!(own < weft && own.is_some(), "its own first, then Weft's: {}", js.contents);

    let ts = gatsby_node(Some("gatsby-node.ts"));
    assert!(ts.contents.contains("export * from './gatsby-node.ts.__weft_backup__.ts';"), "{}", ts.contents);
    assert!(ts.contents.contains("GatsbyNode['onPostBuild']"), "{}", ts.contents);
    let mjs = gatsby_node(Some("gatsby-node.mjs"));
    assert!(mjs.contents.contains("import * as weft from './.weft/gatsby-hook.cjs';"), "{}", mjs.contents);

    let none = gatsby_node(None);
    assert_eq!((none.moved, none.file.as_str()), (None, "gatsby-node.js"));
    assert!(none.contents.ends_with("module.exports = require('./.weft/gatsby-hook.cjs');\n"));
}

#[test]
fn reads_the_routes_from_what_the_hook_left_and_names_the_file_when_it_cannot() {
    let written =
        r#"{"trailingSlash":"never","pathPrefix":"","redirects":[{"fromPath":"/a","toPath":"/b"}]}"#;
    let files = MemoryFiles::new(&[(GATSBY_ROUTING, written)]);
    let routes = PackageJson.hooked_routes(&files, BuildHook::Gatsby).unwrap().unwrap_or_default();
    assert!(routes.routes.len() > 3, "{routes:?}");
    assert_eq!(routes.refused, None);
    assert_eq!(PackageJson.hooked_routes(&MemoryFiles::new(&[]), BuildHook::Gatsby).ok(), Some(None));
    let broken = MemoryFiles::new(&[(GATSBY_ROUTING, "{")]);
    let error = PackageJson.hooked_routes(&broken, BuildHook::Gatsby).err();
    assert!(matches!(error, Some(ConfigError::Invalid { file, .. }) if file == GATSBY_ROUTING));
}
