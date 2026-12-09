use super::*;

fn query(op: TransformOp, key: TransformKey, args: &[&str]) -> Transform {
    let args = args.iter().map(|arg| (*arg).to_owned()).collect();
    Transform {
        env: Vec::new(),
        scope: TransformScope::RequestQuery,
        op,
        key: Some(key),
        args,
        fallback: false,
    }
}

fn named(name: &str) -> TransformKey {
    TransformKey::Named(name.to_owned())
}

#[test]
fn deletes_a_parameter_however_its_name_is_written() {
    let delete = query(TransformOp::Delete, named("__pathname"), &[]);
    let asked = "a=1&__pathname=/x&%5F%5Fpathname=/y&b=2&__pathname";
    assert_eq!(delete.query(Some(asked)).as_deref(), Some("a=1&b=2"));
    assert_eq!(delete.query(Some("__pathname=/x")), None);
    assert_eq!(delete.query(None), None);
}

#[test]
fn sets_a_parameter_in_place_of_every_value_it_had_and_appends_beside_them() {
    let set = query(TransformOp::Set, named("page"), &["2", "a b&c"]);
    assert_eq!(set.query(Some("page=1&q=x&page=3")).as_deref(), Some("q=x&page=2&page=a%20b%26c"));
    assert_eq!(set.query(None).as_deref(), Some("page=2&page=a%20b%26c"));
    let append = query(TransformOp::Append, named("tag"), &["new"]);
    assert_eq!(append.query(Some("tag=old")).as_deref(), Some("tag=old&tag=new"));
}

#[test]
fn a_tested_key_reaches_only_the_parameters_there() {
    let utm = TransformKey::Where(vec![KeyTest::Prefix("utm_".to_owned())]);
    let delete = query(TransformOp::Delete, utm.clone(), &[]);
    assert_eq!(delete.query(Some("utm_source=a&q=x&utm_medium=b")).as_deref(), Some("q=x"));
    let set = query(TransformOp::Set, utm, &["weft"]);
    assert_eq!(set.query(Some("q=x")).as_deref(), Some("q=x"));
    assert_eq!(set.query(Some("utm_a=1&utm_a=2&q")).as_deref(), Some("q&utm_a=weft"));
}

#[test]
fn a_query_parameters_name_is_matched_as_written_and_a_headers_in_any_case() {
    assert!(!named("Page").reaches("page", false));
    assert!(named("X-Data").reaches("x-data", true));
    let tests = TransformKey::Where(vec![KeyTest::Suffix("-ID".to_owned()), KeyTest::Neq("x-id".to_owned())]);
    assert!(tests.reaches("x-request-id", true));
    assert!(!tests.reaches("X-ID", true));
    assert!(!tests.reaches("x-request-id", false));
}

#[test]
fn each_test_of_a_key_holds_as_its_name_says() {
    let passes = |test: KeyTest, key: &str| TransformKey::Where(vec![test]).reaches(key, false);
    let list = || vec!["a".to_owned(), "b".to_owned()];
    assert!(passes(KeyTest::Eq("a".to_owned()), "a") && !passes(KeyTest::Eq("a".to_owned()), "b"));
    assert!(passes(KeyTest::In(list()), "b") && !passes(KeyTest::In(list()), "c"));
    assert!(passes(KeyTest::NotIn(list()), "c") && !passes(KeyTest::NotIn(list()), "a"));
    assert!(passes(KeyTest::Above("2".to_owned()), "3") && !passes(KeyTest::Above("2".to_owned()), "2"));
    assert!(
        passes(KeyTest::AtLeast("2".to_owned()), "2") && !passes(KeyTest::AtLeast("2".to_owned()), "1.5")
    );
    assert!(passes(KeyTest::Below("2".to_owned()), "1") && !passes(KeyTest::Below("2".to_owned()), "x"));
    assert!(
        passes(KeyTest::AtMost("2.5".to_owned()), "2.5") && !passes(KeyTest::AtMost("2".to_owned()), "3")
    );
}

#[test]
fn a_named_key_is_reached_whether_or_not_it_is_there_and_a_tested_one_once() {
    let present = ["X-A", "x-a", "x-b"];
    assert_eq!(named("x-new").keys(present.into_iter(), true), vec!["x-new".to_owned()]);
    let tests = TransformKey::Where(vec![KeyTest::Prefix("x-".to_owned())]);
    assert_eq!(tests.keys(present.into_iter(), true), vec!["X-A".to_owned(), "x-b".to_owned()]);
}

#[test]
fn the_path_a_function_is_given_is_set_only_to_a_path_from_the_root() {
    let path = |args: &[&str], fallback| Transform {
        env: Vec::new(),
        scope: TransformScope::RequestPath,
        op: TransformOp::Set,
        key: None,
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        fallback,
    };
    assert_eq!(path(&["/inner/a"], false).path(None).as_deref(), Some("/inner/a"));
    assert_eq!(path(&["/inner/a"], false).path(Some("/was".to_owned())).as_deref(), Some("/inner/a"));
    assert_eq!(path(&["/inner/a"], true).path(Some("/was".to_owned())).as_deref(), Some("/was"));
    assert_eq!(path(&["/inner/a"], true).path(None).as_deref(), Some("/inner/a"));
    for refused in ["inner", "//evil.example/x", "/a?b=1", "/a#b", "/a b", "/a\u{7f}"] {
        assert_eq!(path(&[refused], false).path(None), None, "{refused}");
    }
    assert_eq!(path(&[], false).path(None), None);
}

#[test]
fn reads_a_parameter_as_an_app_does() {
    assert_eq!(decoded("%5F_path+name%2"), "__path name%2");
    assert_eq!(decoded("caf%C3%A9"), "café");
    assert_eq!(encoded("a b/é"), "a%20b%2F%C3%A9");
}

#[test]
fn a_header_transform_changes_what_the_later_routes_read_as_the_router_changes_the_request() {
    let headers = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
        pairs.iter().map(|(n, v)| ((*n).to_owned(), (*v).to_owned())).collect()
    };
    let named = |op, key: &str, args: &[&str]| Transform {
        env: Vec::new(),
        scope: TransformScope::RequestHeaders,
        op,
        key: Some(TransformKey::Named(key.to_owned())),
        args: args.iter().map(|a| (*a).to_owned()).collect(),
        fallback: false,
    };
    let mut seen = headers(&[("x-kit", "visitor"), ("accept", "*/*")]);
    named(TransformOp::Set, "X-Kit", &["isr"]).headers(&mut seen);
    assert_eq!(seen, headers(&[("accept", "*/*"), ("x-kit", "isr")]));
    named(TransformOp::Append, "x-kit", &["two", "three"]).headers(&mut seen);
    assert_eq!(seen, headers(&[("accept", "*/*"), ("x-kit", "isr"), ("x-kit", "two"), ("x-kit", "three")]));
    let debug = Transform {
        key: Some(TransformKey::Where(vec![KeyTest::Prefix("x-".to_owned())])),
        ..named(TransformOp::Delete, "", &[])
    };
    debug.headers(&mut seen);
    assert_eq!(seen, headers(&[("accept", "*/*")]));
}
