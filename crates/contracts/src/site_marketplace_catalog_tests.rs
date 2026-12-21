use weft_domain::marketplace::catalog;

use super::*;

#[test]
fn web_site_marketplace_catalog_matches_the_domain() {
    let path = format!("{}/../../{SITE_CATALOG_PATH}", env!("CARGO_MANIFEST_DIR"));
    let wanted = written();
    if std::env::var_os("WEFT_WRITE").is_some() {
        if let Some(parent) = std::path::Path::new(&path).parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&path, &wanted).unwrap();
    }
    let found = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        found == wanted,
        "{SITE_CATALOG_PATH} is not the domain catalog's: run \
         `WEFT_WRITE=1 cargo nextest run -p weft-contracts site_marketplace` and commit it"
    );
}

#[test]
fn every_domain_catalog_entry_is_in_the_site_document_once_in_order() {
    let document = document();
    let apps = document["apps"].as_array().expect("apps array");
    let domain = catalog();
    assert_eq!(apps.len(), domain.len(), "site catalog length must match domain::catalog()");
    for (i, (site, entry)) in apps.iter().zip(domain.iter()).enumerate() {
        assert_eq!(site["id"], entry.id.as_str(), "entry {i} id");
        assert_eq!(site["name"], entry.name, "entry {i} name");
        assert_eq!(site["summary"], entry.summary, "entry {i} summary");
        assert_eq!(site["category"], entry.category.as_str(), "entry {i} category");
        assert_eq!(site["category_label"], entry.category.label(), "entry {i} category_label");
        assert_eq!(site["status"], entry.status.as_str(), "entry {i} status");
        assert_eq!(site["recommended"], entry.recommended, "entry {i} recommended");
        let exports = site["exports"].as_array().expect("exports");
        assert_eq!(exports.len(), entry.exports.len(), "entry {i} exports");
        for (j, export) in entry.exports.iter().enumerate() {
            assert_eq!(exports[j]["name"], export.name, "entry {i} export {j}");
            assert_eq!(exports[j]["summary"], export.summary, "entry {i} export {j} summary");
        }
    }
}

#[test]
fn available_templates_carry_a_provision_command() {
    let document = document();
    for app in document["apps"].as_array().unwrap() {
        let status = app["status"].as_str().unwrap();
        let provision = app["provision"].as_str().unwrap();
        if status == "available" {
            assert!(
                provision.starts_with("weft marketplace provision "),
                "{} should show a provision command, got {provision}",
                app["id"]
            );
        } else {
            assert!(provision.is_empty(), "{} is coming soon and must not provision", app["id"]);
        }
    }
}
