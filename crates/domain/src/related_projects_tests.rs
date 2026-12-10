use super::*;

fn api(preview: Option<&str>) -> RelatedProject {
    RelatedProject {
        id: "prj_weftapi".to_owned(),
        name: "api".to_owned(),
        imported_from: Some("prj_vercelapi".to_owned()),
        production: "api.weft.test".to_owned(),
        preview: preview.map(ToOwned::to_owned),
    }
}

fn docs() -> RelatedProject {
    RelatedProject {
        id: "prj_weftdocs".to_owned(),
        name: "docs".to_owned(),
        imported_from: None,
        production: "docs.example.com".to_owned(),
        preview: None,
    }
}

fn named(entries: &[&str]) -> Vec<String> {
    entries.iter().map(|entry| (*entry).to_owned()).collect()
}

fn read(var: &str) -> serde_json::Value {
    serde_json::from_str(var).unwrap()
}

#[test]
fn gives_the_same_branchs_preview_and_production_as_vercel_writes_them() {
    let related = related_projects(&named(&["api"]), &[api(Some("feature-cart--api.preview.test"))]).unwrap();
    assert_eq!(
        read(&related.var),
        serde_json::json!([{
            "project": { "id": "prj_weftapi", "name": "api" },
            "production": { "alias": "api.weft.test" },
            "preview": { "branch": "feature-cart--api.preview.test" },
        }])
    );
    assert!(related.unknown.is_empty());
}

#[test]
fn gives_no_preview_where_the_branch_has_none_ready() {
    let related = related_projects(&named(&["api"]), &[api(None)]).unwrap();
    assert_eq!(read(&related.var)[0]["preview"], serde_json::json!({}));
    assert_eq!(read(&related.var)[0]["production"]["alias"], "api.weft.test");
}

#[test]
fn finds_a_project_by_weft_id_name_or_the_vercel_id_it_was_imported_from() {
    for entry in ["prj_weftapi", "api", "prj_vercelapi"] {
        let related = related_projects(&named(&[entry]), &[api(None), docs()]).unwrap();
        assert_eq!(read(&related.var)[0]["project"]["name"], "api", "{entry}");
    }
}

#[test]
fn says_which_entries_name_no_project_it_knows() {
    let related = related_projects(&named(&["prj_unknown", "docs"]), &[api(None), docs()]).unwrap();
    assert_eq!(related.unknown, ["prj_unknown"]);
    assert_eq!(read(&related.var).as_array().unwrap().len(), 1);
    assert_eq!(read(&related.var)[0]["project"]["name"], "docs");
}

#[test]
fn takes_the_first_three_entries_and_each_project_once() {
    let known = [api(None), docs()];
    let related = related_projects(&named(&["api", "prj_vercelapi", "docs", "prj_fourth"]), &known).unwrap();
    let names: Vec<_> =
        read(&related.var).as_array().unwrap().iter().map(|p| p["project"]["name"].clone()).collect();
    assert_eq!(names, ["api", "docs"]);
    assert!(related.unknown.is_empty(), "the fourth entry is past Vercel's three");
}

#[test]
fn names_nothing_where_the_file_names_no_project() {
    assert_eq!(related_projects(&[], &[api(None)]), None);
}

#[test]
fn an_empty_list_where_none_it_names_is_known() {
    let related = related_projects(&named(&["web"]), &[]).unwrap();
    assert_eq!(related.var, "[]");
    assert_eq!(related.unknown, ["web"]);
}

#[test]
fn reads_back_from_the_wire_without_what_it_lacks() {
    let wire = r#"{"id":"prj_weftdocs","name":"docs","production":"docs.example.com"}"#;
    assert_eq!(serde_json::from_str::<RelatedProject>(wire).unwrap(), docs());
    assert_eq!(serde_json::to_string(&docs()).unwrap(), wire);
}

#[test]
fn escapes_what_json_would_read_as_its_own() {
    let mut odd = docs();
    odd.name = "a\"b\\c\nd".to_owned();
    let related = related_projects(&named(&["prj_weftdocs"]), &[odd]).unwrap();
    assert_eq!(read(&related.var)[0]["project"]["name"], "a\"b\\c\nd");
}
