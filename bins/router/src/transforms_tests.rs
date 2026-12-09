use weft_domain::{KeyTest, TransformKey};

use super::*;

fn header(scope: TransformScope, op: TransformOp, key: TransformKey, args: &[&str]) -> Transform {
    let args = args.iter().map(|arg| (*arg).to_owned()).collect();
    Transform { env: Vec::new(), scope, op, key: Some(key), args, fallback: false }
}

fn named(name: &str) -> TransformKey {
    TransformKey::Named(name.to_owned())
}

fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in pairs {
        headers.append(*name, HeaderValue::from_static(value));
    }
    headers
}

fn values(headers: &HeaderMap, name: &str) -> Vec<String> {
    headers.get_all(name).iter().map(|v| v.to_str().unwrap_or_default().to_owned()).collect()
}

#[test]
fn sets_appends_and_deletes_a_requests_headers_in_order() {
    let mut asked =
        headers(&[("x-a", "1"), ("x-a", "2"), ("x-b", "keep"), ("x-debug-one", "1"), ("X-Debug-Two", "2")]);
    let debug = TransformKey::Where(vec![
        KeyTest::Prefix("X-DEBUG-".to_owned()),
        KeyTest::Neq("x-debug-two".to_owned()),
    ]);
    let transforms = [
        header(TransformScope::RequestHeaders, TransformOp::Set, named("X-A"), &["3"]),
        header(TransformScope::RequestHeaders, TransformOp::Append, named("x-b"), &["more", "and more"]),
        header(TransformScope::RequestHeaders, TransformOp::Delete, debug, &[]),
        header(TransformScope::ResponseHeaders, TransformOp::Delete, named("x-b"), &[]),
    ];
    request(&mut asked, &transforms);
    assert_eq!(values(&asked, "x-a"), ["3"]);
    assert_eq!(
        values(&asked, "x-b"),
        ["keep", "more", "and more"],
        "the response's transform is not the request's"
    );
    assert!(asked.get("x-debug-one").is_none());
    assert_eq!(values(&asked, "x-debug-two"), ["2"]);
}

#[test]
fn appends_each_cookie_to_the_response_as_sveltekits_skew_protection_does() {
    let mut answered = headers(&[("set-cookie", "app=1"), ("x-powered-by", "kit")]);
    let transforms = [
        header(
            TransformScope::ResponseHeaders,
            TransformOp::Append,
            named("Set-Cookie"),
            &["__vdpl=a", "__vdpl=; Path=/v"],
        ),
        header(TransformScope::ResponseHeaders, TransformOp::Delete, named("x-powered-by"), &[]),
    ];
    response(&mut answered, &transforms);
    assert_eq!(values(&answered, "set-cookie"), ["app=1", "__vdpl=a", "__vdpl=; Path=/v"]);
    assert!(answered.get("x-powered-by").is_none());
}

#[test]
fn never_reaches_the_routers_own_headers_or_a_messages_framing() {
    let mut asked = headers(&[
        ("x-weft-identity", "signed.by.the.server"),
        ("content-length", "5"),
        ("x-weft-other", "1"),
    ]);
    let weft = TransformKey::Where(vec![KeyTest::Prefix("x-weft-".to_owned())]);
    let transforms = [
        header(TransformScope::RequestHeaders, TransformOp::Set, named("x-weft-identity"), &["forged"]),
        header(TransformScope::RequestHeaders, TransformOp::Set, named("x-weft-function"), &["another"]),
        header(TransformScope::RequestHeaders, TransformOp::Delete, weft, &[]),
        header(TransformScope::RequestHeaders, TransformOp::Set, named("Content-Length"), &["0"]),
        header(TransformScope::RequestHeaders, TransformOp::Append, named("transfer-encoding"), &["chunked"]),
    ];
    request(&mut asked, &transforms);
    assert_eq!(values(&asked, "x-weft-identity"), ["signed.by.the.server"]);
    assert!(asked.get("x-weft-function").is_none());
    assert!(asked.get("x-weft-other").is_none(), "a header of the app's own is reached");
    assert_eq!(values(&asked, "content-length"), ["5"]);
    assert!(asked.get("transfer-encoding").is_none());
    let mut answered = headers(&[("content-length", "2")]);
    response(
        &mut answered,
        &[header(TransformScope::ResponseHeaders, TransformOp::Delete, named("content-length"), &[])],
    );
    assert_eq!(values(&answered, "content-length"), ["2"]);
}

#[test]
fn passes_by_a_value_no_header_can_carry() {
    let mut asked = headers(&[]);
    let transform =
        header(TransformScope::RequestHeaders, TransformOp::Set, named("x-note"), &["line\nbreak", "fine"]);
    request(&mut asked, &[transform]);
    assert_eq!(values(&asked, "x-note"), ["fine"]);
}
