use weft_contracts::OPERATIONS;

use super::*;

fn operation(id: &str) -> &'static Operation {
    OPERATIONS.iter().find(|op| op.id == id).unwrap()
}

fn body(id: &str, body: &str) -> Result<Vec<String>, String> {
    said_in_body(operation(id), body.as_bytes()).map(|said| said.keys().cloned().collect())
}

fn query(id: &str, query: &str) -> Result<Vec<String>, String> {
    let uri = format!("/v1/x?{query}").parse().unwrap();
    said_in_query(operation(id), &uri).map(|said| said.keys().cloned().collect())
}

#[test]
fn reads_what_the_operation_takes_and_nothing_from_an_empty_body() {
    assert_eq!(
        body("env.set", r#"{"value":"x","environments":"preview"}"#).unwrap(),
        ["environments", "value"]
    );
    assert_eq!(body("env.set", "").unwrap(), [""; 0]);
    assert_eq!(body("projects.rollback", "{}").unwrap(), [""; 0]);
    assert_eq!(query("env.unset", "dry_run=true&no_redeploy=true").unwrap(), ["dry_run", "no_redeploy"]);
}

#[test]
fn refuses_a_body_that_is_no_json_object() {
    for text in [r#"["previews-and-production"]"#, "7", r#""preview""#, "null", "not json", r#"{"value""#] {
        assert!(body("bypass.create", text).is_err(), "{text}");
    }
}

#[test]
fn refuses_a_field_the_operation_lacks_saying_what_it_takes() {
    let refused = body("env.set", r#"{"value":"x","environment":"preview"}"#).unwrap_err();
    assert!(refused.contains("env.set does not take `environment`"), "{refused}");
    assert!(refused.contains("`environments`"), "{refused}");
    let refused = body("projects.rollback", r#"{"dry_run":true}"#).unwrap_err();
    assert!(refused.contains("takes nothing"), "{refused}");
}

#[test]
fn refuses_an_input_said_where_it_is_not_read() {
    assert!(query("env.set", "dry_run=true").unwrap_err().contains("in its JSON body"));
    assert!(body("env.unset", r#"{"dry_run":true}"#).unwrap_err().contains("in its query string"));
    assert!(body("env.set", r#"{"value":"x","name":"blog"}"#).unwrap_err().contains("the request's path"));
    assert!(query("env.unset", "key=OTHER").unwrap_err().contains("the request's path"));
}

#[test]
fn refuses_a_parameter_given_twice() {
    assert!(query("env.unset", "dry_run=false&dry_run=true").unwrap_err().contains("twice"));
}

/// The last would be the one a scope is judged by, and the handler refuses both only after: nobody is told a scope let
/// `production` by.
#[test]
fn refuses_a_field_given_twice_however_it_is_written() {
    for said in [
        r#"{"value":"x","environments":"production","environments":"preview"}"#,
        r#"{"value":"x","environments":"preview","environments":"preview"}"#,
        r#"{"value":"x","environments":"production","environment\u0073":"preview"}"#,
        r#"{"value":"x","environments":null,"environments":"preview"}"#,
    ] {
        assert_eq!(body("env.set", said).unwrap_err(), "`environments` is given twice", "{said}");
    }
}

#[test]
fn an_input_reads_as_left_out_text_or_unreadable() {
    let inputs: Inputs =
        [("a", Value::Null), ("b", "".into()), ("c", "x".into()), ("d", 7.into())].into_iter().collect();
    let said = ["a", "b", "c", "d", "e"].map(|name| inputs.said(name));
    assert_eq!(said, [Said::LeftOut, Said::LeftOut, Said::Text("x"), Said::Unreadable, Said::LeftOut]);
}
