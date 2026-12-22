use super::*;

/// A request of the newest revision, from a client that can do `able`.
fn asked(method: &str, version: &str, able: &Value) -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": {
        "name": "deploy",
        "_meta": {"io.modelcontextprotocol/protocolVersion": version, "io.modelcontextprotocol/clientCapabilities": able}
    }})
}

fn beside(method: &'static str) -> Headers<'static> {
    Headers { version: Some(NEWEST), method: Some(method), name: Some("deploy") }
}

/// The code a request is refused with, and its status.
fn code(request: &Value, headers: Option<&Headers<'_>>) -> (i64, u16) {
    let refused = of(&json!(1), request, headers).expect_err("it is refused");
    (refused.answer["error"]["code"].as_i64().unwrap(), refused.status)
}

/// Nothing a client of before sends is held to the newest's rules: not a header of its own version, not a version its
/// handshake asks for, and not a `_meta` it uses for something else.
#[test]
fn a_client_with_a_handshake_is_one_of_before_whatever_else_it_sends() {
    let hello = json!({"id": 1, "method": "initialize", "params": {"protocolVersion": "2026-07-28"}});
    let progress =
        json!({"id": 1, "method": "tools/call", "params": {"name": "deploy", "_meta": {"progressToken": 7}}});
    for request in [&hello, &progress, &asked("tools/list", "2025-11-25", &json!({}))] {
        for version in [None, Some("2025-03-26"), Some("2025-06-18"), Some("2025-11-25")] {
            let headers = Headers { version, ..Headers::default() };
            assert_eq!(of(&json!(1), request, Some(&headers)), Ok(Revision::Older), "{version:?} {request}");
        }
        assert_eq!(of(&json!(1), request, None), Ok(Revision::Older), "{request}");
    }
}

#[test]
fn a_client_of_the_newest_says_so_in_each_request_and_in_its_headers() {
    let request = asked("tools/call", NEWEST, &json!({}));
    let none = Capabilities::default();
    assert_eq!(of(&json!(1), &request, Some(&beside("tools/call"))), Ok(Revision::Newest(none)));
    // Over stdin there are no headers to say it again.
    assert_eq!(of(&json!(1), &request, None), Ok(Revision::Newest(none)));
    let encoded = Headers { name: Some("=?base64?ZGVwbG95?="), ..beside("tools/call") };
    assert_eq!(of(&json!(1), &request, Some(&encoded)), Ok(Revision::Newest(none)));
}

/// What stands in front of a server may read the headers alone, so a header that says one tool beside a body that calls
/// another is refused, and so is one left out.
#[test]
fn a_header_that_is_not_what_the_body_says_is_refused() {
    let request = asked("tools/call", NEWEST, &json!({}));
    let good = beside("tools/call");
    for headers in [
        Headers { version: None, ..good },
        Headers { version: Some("2025-11-25"), ..good },
        Headers { method: None, ..good },
        Headers { method: Some("tools/list"), ..good },
        Headers { name: None, ..good },
        Headers { name: Some("whoami"), ..good },
        Headers { name: Some("=?base64?d2hvYW1p?="), ..good },
        Headers { name: Some("=?base64?!?="), ..good },
    ] {
        assert_eq!(code(&request, Some(&headers)), (HEADER_MISMATCH, 400), "{headers:?}");
    }
    let read = json!({"id": 1, "method": "resources/read", "params": {"uri": "skill://a", "_meta": request["params"]["_meta"]}});
    let other = Headers { version: Some(NEWEST), method: Some("resources/read"), name: Some("skill://b") };
    assert_eq!(code(&read, Some(&other)), (HEADER_MISMATCH, 400));
}

#[test]
fn a_request_that_leaves_out_what_the_newest_asks_for_is_told_what() {
    let bare = json!({"id": 1, "method": "tools/list"});
    assert_eq!(code(&bare, Some(&beside("tools/list"))), (INVALID_PARAMS, 400));
    // Whoever asks what is served has no handshake, so it is held to these rules too.
    assert_eq!(code(&json!({"id": 1, "method": "server/discover"}), None), (INVALID_PARAMS, 400));
    let mut silent = asked("tools/list", NEWEST, &json!({}));
    silent["params"]["_meta"][CAPABILITIES_KEY] = Value::Null;
    assert_eq!(code(&silent, Some(&beside("tools/list"))), (INVALID_PARAMS, 400));
}

#[test]
fn a_version_not_served_is_answered_with_those_that_are() {
    let request = asked("tools/list", "2027-01-01", &json!({}));
    let headers = Headers { version: Some("2027-01-01"), ..beside("tools/list") };
    let refused = of(&json!(1), &request, Some(&headers)).unwrap_err();
    assert_eq!(refused.status, 400);
    assert_eq!(refused.answer["error"]["code"], UNSUPPORTED_VERSION);
    assert_eq!(
        refused.answer["error"]["data"],
        json!({"requested": "2027-01-01", "supported": ["2026-07-28", "2025-11-25", "2025-06-18", "2025-03-26"]})
    );
}

#[test]
fn what_a_client_can_do_is_what_it_says_in_that_request() {
    let able = |said: Value| match of(&json!(1), &asked("tools/list", NEWEST, &said), None) {
        Ok(Revision::Newest(able)) => (able.form, able.url, able.tasks),
        other => panic!("{other:?}"),
    };
    assert_eq!(able(json!({})), (false, false, false));
    assert_eq!(able(json!({"elicitation": {}})), (true, false, false), "a client that knows forms alone");
    assert_eq!(able(json!({"elicitation": {"form": {}, "url": {}}})), (true, true, false));
    assert_eq!(able(json!({"elicitation": {"url": {}}})), (false, true, false));
    assert_eq!(able(json!({"extensions": {"io.modelcontextprotocol/tasks": {}}})), (false, false, true));
    assert_eq!(
        able(json!({"elicitation": true, "extensions": {"io.modelcontextprotocol/tasks": 1}})),
        (false, false, false)
    );
}

#[test]
fn every_result_says_whether_it_is_whole_and_whose_it_is() {
    let kept = for_everyone(json!({"tools": []}));
    assert_eq!(kept["resultType"], "complete");
    assert_eq!(kept["_meta"][SERVER_KEY]["name"], "weft");
    assert_eq!((&kept["ttlMs"], &kept["cacheScope"]), (&json!(300_000), &json!("public")));
    let once = complete(json!({"content": [], "_meta": {"ui": {}}}));
    assert!(once["ttlMs"].is_null() && once["_meta"]["ui"].is_object(), "{once}");
}
