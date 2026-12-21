use super::{is_unscoped_production, shape, unscoped_hosts_in};
use std::path::Path;

#[test]
fn flags_literal_and_shell_unscoped_hosts() {
    assert_eq!(
        unscoped_hosts_in(r#"curl -H "Host: shop.weft.localhost" http://127.0.0.1/"#),
        vec!["shop.weft.localhost".to_owned()]
    );
    assert_eq!(unscoped_hosts_in(r#"Host: $1.weft.localhost"#), vec!["$1.weft.localhost".to_owned()]);
    assert_eq!(unscoped_hosts_in(r#"Host: $name.weft.localhost"#), vec!["$name.weft.localhost".to_owned()]);
    assert_eq!(
        unscoped_hosts_in("http://feature--shop.preview.weft.localhost:8180/"),
        vec!["feature--shop.preview.weft.localhost".to_owned()]
    );
}

#[test]
fn allows_scoped_hosts_platform_hosts_and_placeholders() {
    assert!(unscoped_hosts_in("Host: shop-1757ems0.weft.localhost").is_empty());
    assert!(unscoped_hosts_in("http://feature--shop-1757ems0.preview.weft.localhost/").is_empty());
    assert!(unscoped_hosts_in("Host: app.weft.localhost").is_empty());
    assert!(unscoped_hosts_in("*.weft.localhost").is_empty());
    assert!(unscoped_hosts_in("alerts@weft.localhost").is_empty());
    assert!(unscoped_hosts_in("http://__SITE_HOST__:8180/").is_empty());
    assert!(unscoped_hosts_in("cname: shop-<scope>.weft.localhost").is_empty());
    assert!(unscoped_hosts_in("www.weft.localhost").is_empty());
}

#[test]
fn unscoped_production_detects_project_slugs_only() {
    assert!(is_unscoped_production("shop"));
    assert!(is_unscoped_production("my-app"));
    assert!(!is_unscoped_production("shop-1757ems0"));
    assert!(!is_unscoped_production("app"));
    assert!(!is_unscoped_production("__SITE_HOST__"));
}

#[test]
fn repo_tools_pass_the_check() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    assert_eq!(shape(&root), Vec::<String>::new(), "{:?}", shape(&root));
}
