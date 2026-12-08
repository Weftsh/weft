use super::{ConditionField, Seen};

fn seen(headers: &[(&str, &str)]) -> Seen {
    let headers = headers.iter().map(|(n, v)| ((*n).to_owned(), (*v).to_owned())).collect();
    Seen { host: "shop.weft.test".to_owned(), headers }
}

#[test]
fn reads_each_part_of_a_request_a_condition_names() {
    let request = seen(&[
        ("x-flag", "on"),
        ("X-Flag", "again"),
        ("cookie", "theme=dark; session=abc=def"),
        ("cookie", "lang=en"),
    ]);
    let values = |field, key: Option<&str>, query| request.values(field, key, query);
    assert_eq!(values(ConditionField::Host, None, None), ["shop.weft.test"]);
    // A header by its name in any case, every value it has.
    assert_eq!(values(ConditionField::Header, Some("X-FLAG"), None), ["on", "again"]);
    assert!(values(ConditionField::Header, Some("x-other"), None).is_empty());
    // A cookie from any `cookie` header, its value whole after the first `=`.
    assert_eq!(values(ConditionField::Cookie, Some("session"), None), ["abc=def"]);
    assert_eq!(values(ConditionField::Cookie, Some("lang"), None), ["en"]);
    assert!(values(ConditionField::Cookie, Some("Theme"), None).is_empty());
}

#[test]
fn reads_a_query_parameter_by_its_decoded_name_and_gives_its_decoded_value() {
    let request = seen(&[]);
    let query = Some("%5F%5Fpathname=%2Fblog%2Fa&flag&q=a+b&q=c");
    let values = |key| request.values(ConditionField::Query, Some(key), query);
    assert_eq!(values("__pathname"), ["/blog/a"]);
    assert_eq!(values("flag"), [""]);
    assert_eq!(values("q"), ["a b", "c"]);
    assert!(values("Q").is_empty());
    assert!(request.values(ConditionField::Query, Some("q"), None).is_empty());
}
