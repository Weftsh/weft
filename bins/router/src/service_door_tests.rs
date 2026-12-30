use std::sync::Arc;

use axum::body::Body;
use weft_testkit::TempDir;

use super::*;

const HOST: &str = "agents-x1.weft.test";
const PASSWORD: &str = "s3cret:with a colon?>";

fn encoded(user: &str, password: &str) -> String {
    STANDARD.encode(format!("{user}:{password}"))
}

/// The service's name and password as a header, and as its cookie over HTTPS.
fn right() -> (String, String) {
    let sent = encoded("opencode", PASSWORD);
    (format!("Basic {sent}"), format!("__Host-weft_service={sent}"))
}

fn asks(method: &str, uri: &str, headers: &[(&str, &str)]) -> Request {
    let request = Request::builder().method(method).uri(uri).header("host", HOST);
    headers
        .iter()
        .fold(request, |request, (name, value)| request.header(*name, *value))
        .body(Body::empty())
        .unwrap()
}

fn judged_by(digest: Option<&str>, scheme: &str, request: Request) -> Answer {
    let dir = TempDir::new("router-service-door");
    let state = RouterState::new(dir.path()).with_scheme(scheme);
    let lock = Lock { service: "agents", user: "opencode", digest, parameter: Some("auth_token") };
    judge(&state, &lock, request)
}

fn judged(request: Request) -> Answer {
    judged_by(Some(&RandomTokens.digest(PASSWORD)), "https", request)
}

/// What the program is sent, and the cookie set.
#[track_caller]
fn let_in(answer: Answer) -> (Request, Option<String>) {
    match answer {
        Answer::LetIn(request, set) => (*request, set.map(|set| set.to_str().unwrap().to_owned())),
        Answer::SignIn(_) => panic!("asked to sign in"),
        Answer::Refused(_) => panic!("refused"),
    }
}

/// The 401, and whether it has the browser ask.
#[track_caller]
fn sign_in(answer: Answer) -> (Response, bool) {
    let Answer::SignIn(response) = answer else { panic!("not asked to sign in") };
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let asks =
        response.headers().get("www-authenticate").map(|ask| ask.to_str().unwrap().starts_with("Basic "));
    (response, asks == Some(true))
}

#[track_caller]
fn refused(answer: Answer) {
    let Answer::Refused(response) = answer else { panic!("not refused") };
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[test]
fn the_right_password_is_let_in_from_the_header_the_query_and_the_cookie() {
    let (header, cookie) = right();
    let sent = encoded("opencode", PASSWORD);
    assert!(sent.contains('+') || sent.contains('/'), "what a query has to escape: {sent}");
    let escaped = sent.replace('+', "%2B").replace('/', "%2F").replace('=', "%3D");
    for request in [
        asks("GET", "/", &[("authorization", &header)]),
        asks("POST", "/session", &[("authorization", &header.replace("Basic", "basic"))]),
        asks("GET", &format!("/?a=1&auth_token={escaped}"), &[]),
        asks("GET", &format!("/?auth_token={sent}"), &[]),
        asks("GET", "/", &[("cookie", &format!("theme=dark; {cookie}"))]),
    ] {
        let uri = request.uri().clone();
        let (request, _) = let_in(judged(request));
        assert_eq!(
            request.headers()["authorization"],
            header.as_str(),
            "{uri}: the program is told the same"
        );
        assert_eq!(request.uri(), &uri);
    }
}

#[test]
fn one_right_credential_is_enough_and_is_the_one_the_program_gets() {
    let (header, cookie) = right();
    let old = encoded("opencode", "the old one");
    let old_cookie = format!("__Host-weft_service={old}");
    let old_header = format!("Basic {old}");
    let query = format!("/?auth_token={}", encoded("opencode", PASSWORD).replace('+', "%2B"));
    for request in [
        asks("GET", "/", &[("authorization", &header), ("cookie", &old_cookie)]),
        asks("GET", "/", &[("authorization", &old_header), ("cookie", &cookie)]),
        asks("GET", &query, &[("authorization", &old_header), ("cookie", &old_cookie)]),
    ] {
        let (request, _) = let_in(judged(request));
        let sent: Vec<_> = request.headers().get_all("authorization").iter().collect();
        assert_eq!(sent, [header.as_str()]);
        assert!(!request.headers().contains_key("cookie"));
    }
}

#[test]
fn a_browser_let_in_by_the_header_or_the_query_keeps_the_password_until_it_is_closed() {
    let (header, cookie) = right();
    let query = format!("/?auth_token={}", encoded("opencode", PASSWORD).replace('+', "%2B"));
    let set = format!("{cookie}; Path=/; HttpOnly; SameSite=Lax; Secure");
    let from = ("sec-fetch-site", "none");
    let by_header = asks("GET", "/", &[from, ("authorization", &header)]);
    assert_eq!(let_in(judged(by_header)).1.as_ref(), Some(&set));
    assert_eq!(let_in(judged(asks("GET", &query, &[from]))).1.as_ref(), Some(&set));
    // One that says nothing of where from, but asks for a page.
    let old = asks("GET", "/", &[("accept", "text/html,*/*"), ("authorization", &header)]);
    assert_eq!(let_in(judged(old)).1.as_ref(), Some(&set));

    let kept = asks("GET", "/", &[from, ("authorization", &header), ("cookie", &cookie)]);
    assert_eq!(let_in(judged(kept)).1, None, "it has it already");
    let program = asks("GET", "/", &[("accept", "*/*"), ("authorization", &header)]);
    assert_eq!(let_in(judged(program)).1, None, "a program keeps no cookie");
}

/// Decision 0173: over plain HTTP a browser refuses the prefix, and over HTTPS a sibling host can set the plain name.
#[test]
fn the_cookie_goes_by_the_name_of_the_scheme_and_no_other() {
    let digest = RandomTokens.digest(PASSWORD);
    let (header, cookie) = right();
    let plain = cookie.replace("__Host-", "");
    let asked = asks("GET", "/", &[("accept", "text/html"), ("authorization", &header)]);
    let (_, set) = let_in(judged_by(Some(&digest), "http", asked));
    assert_eq!(set, Some(format!("{plain}; Path=/; HttpOnly; SameSite=Lax")));
    let_in(judged_by(Some(&digest), "http", asks("GET", "/", &[("cookie", &plain)])));
    sign_in(judged(asks("GET", "/", &[("cookie", &plain)])));
}

#[test]
fn the_program_is_sent_the_visitors_own_cookies_and_none_of_wefts() {
    let (_, cookie) = right();
    let sent = format!("theme=dark; {cookie}; weft_service=x; __Host-weft_bypass=t; id=1");
    let (request, _) = let_in(judged(asks("GET", "/", &[("cookie", &sent), ("x-weft-user", "forged")])));
    assert_eq!(request.headers()["cookie"], "theme=dark; id=1");
}

#[tokio::test]
async fn whoever_brings_no_password_or_a_wrong_one_is_told_how_to_get_it_on_every_path() {
    let wrong = [
        encoded("opencode", "wrong"),
        encoded("opencode", ""),
        encoded("admin", PASSWORD),
        encoded("", PASSWORD),
        STANDARD.encode(PASSWORD),
        STANDARD.encode(b"opencode:\xff"),
        "not base64!".to_owned(),
        String::new(),
    ];
    for path in
        ["/", "/global/health", "/doc", "/.well-known/acme-challenge/x", "/.weft/auth", "/favicon.ico"]
    {
        for method in ["GET", "HEAD", "OPTIONS", "POST"] {
            assert!(sign_in(judged(asks(method, path, &[]))).1, "{method} {path}: a program is asked");
        }
    }
    for wrong in &wrong {
        sign_in(judged(asks("GET", "/", &[("authorization", &format!("Basic {wrong}"))])));
        sign_in(judged(asks("GET", "/", &[("cookie", &format!("__Host-weft_service={wrong}"))])));
        let query = format!("/?auth_token={}", wrong.replace(' ', "%20"));
        sign_in(judged(asks("GET", &query, &[])));
    }
    let bearer = format!("Bearer {}", encoded("opencode", PASSWORD));
    let (response, _) = sign_in(judged(asks("GET", "/", &[("authorization", &bearer)])));
    let body = axum::body::to_bytes(response.into_body(), 1024).await.unwrap();
    assert!(String::from_utf8_lossy(&body).contains("`weft marketplace password agents`"));
}

#[test]
fn the_browsers_box_comes_over_a_page_a_person_opens_and_not_for_a_script() {
    let from = |mode| [("sec-fetch-site", "same-origin"), ("sec-fetch-mode", mode)];
    assert!(sign_in(judged(asks("GET", "/", &from("navigate")))).1);
    for mode in ["cors", "same-origin", "no-cors", "websocket"] {
        assert!(!sign_in(judged(asks("GET", "/", &from(mode)))).1, "{mode}");
    }
}

#[test]
fn a_page_of_another_host_is_refused_whatever_the_browser_adds() {
    let (header, cookie) = right();
    let with = |method, more: &[(&str, &str)]| {
        let mut headers = vec![("authorization", header.as_str()), ("cookie", cookie.as_str())];
        headers.extend(more);
        judged(asks(method, "/", &headers))
    };
    for site in ["cross-site", "same-site", "", "Same-Origin"] {
        let from =
            |mode, dest| [("sec-fetch-site", site), ("sec-fetch-mode", mode), ("sec-fetch-dest", dest)];
        refused(with("GET", &from("cors", "empty")));
        refused(with("GET", &from("no-cors", "image")));
        refused(with("GET", &from("websocket", "websocket")));
        refused(with("POST", &from("navigate", "document")));
        for framed in ["iframe", "frame", "object", "embed"] {
            refused(with("GET", &from("navigate", framed)));
        }
        refused(with("GET", &[("sec-fetch-site", site)]));
        let_in(with("GET", &from("navigate", "document")));
    }
    // A link opens the page, and the password is still asked for.
    let link =
        [("sec-fetch-site", "cross-site"), ("sec-fetch-mode", "navigate"), ("sec-fetch-dest", "document")];
    assert!(sign_in(judged(asks("GET", "/", &link))).1);
    refused(with("GET", &[("sec-fetch-site", "same-origin"), ("sec-fetch-site", "cross-site")]));
    for own in ["same-origin", "none"] {
        let_in(with("POST", &[("sec-fetch-site", own)]));
    }
}

#[test]
fn where_the_browser_says_no_site_its_origin_decides() {
    let (header, _) = right();
    let from = |origin: &str| judged(asks("POST", "/", &[("authorization", &header), ("origin", origin)]));
    for own in ["https://agents-x1.weft.test", "https://agents-x1.weft.test:443"] {
        let_in(from(own));
    }
    for other in [
        "null",
        "",
        "agents-x1.weft.test",
        "https://shop.weft.test",
        "https://agents-x1.weft.test.evil.test",
        "https://agents-x1.weft.test@evil.test",
        "https://agents-x1.weft.test:8443",
        "http://agents-x1.weft.test",
    ] {
        refused(from(other));
    }
    let twice = [("origin", "https://agents-x1.weft.test"), ("origin", "https://shop.weft.test")];
    refused(judged(asks("POST", "/", &twice)));
}

#[test]
fn without_a_sha256_to_check_by_nobody_is_let_in() {
    let digest = RandomTokens.digest(PASSWORD);
    let digits = digest.strip_prefix("sha256:").unwrap();
    let asked = |password| {
        let (_, cookie) = right();
        asks(
            "GET",
            "/",
            &[("authorization", &format!("Basic {}", encoded("opencode", password))), ("cookie", &cookie)],
        )
    };
    for good in [digest.as_str(), digits, &digits.to_uppercase()] {
        let_in(judged_by(Some(good), "https", asked(PASSWORD)));
    }
    let short = &digits[..63];
    let long = format!("{digits}0");
    let other = format!("sha512:{digits}");
    let no_hex = format!("{short}g");
    for bad in [
        None,
        Some(""),
        Some("sha256:"),
        Some(short),
        Some(&long),
        Some(&other),
        Some(&no_hex),
        Some(PASSWORD),
    ] {
        sign_in(judged_by(bad, "https", asked(PASSWORD)));
    }
    // The digest of no password at all lets in nobody either.
    let empty = RandomTokens.digest("");
    let asked = asks("GET", "/", &[("authorization", &format!("Basic {}", encoded("opencode", "")))]);
    sign_in(judged_by(Some(&empty), "https", asked));
}

#[test]
fn nothing_a_request_brings_is_in_the_log() {
    let dir = TempDir::new("router-service-door-log");
    let path = dir.path().join("log");
    let file = Arc::new(std::fs::File::create(&path).unwrap());
    let log = tracing_subscriber::fmt().with_max_level(tracing::Level::TRACE).with_writer(file).finish();
    let (header, cookie) = right();
    weft_testkit::heard_by(log, || {
        tracing::trace!("heard");
        let query = format!("/?auth_token={}", encoded("opencode", "wrong"));
        let_in(judged(asks("GET", &query, &[("authorization", &header), ("cookie", &cookie)])));
        sign_in(judged(asks("GET", &query, &[])));
        refused(judged(asks("GET", &query, &[("sec-fetch-site", "cross-site"), ("cookie", &cookie)])));
    });
    let written = std::fs::read_to_string(&path).unwrap();
    assert!(written.contains("heard") && written.lines().count() == 1, "{written}");
}
