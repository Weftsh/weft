use std::io::{BufRead, BufReader, Read, Write};
use std::sync::mpsc;

use super::*;
use weft_domain::{Outside, Property};
use weft_testkit::time_that_ran::Limit;

fn run(test: impl std::future::Future<Output = ()>) {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(test);
}

/// A PostHog on this machine that answers 200 and hands over every body it was sent.
fn posthog_here() -> (String, mpsc::Receiver<(String, Value)>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let host = format!("http://{}", listener.local_addr().unwrap());
    let (sent, received) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(&stream);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let mut length = 0;
            loop {
                let mut header = String::new();
                reader.read_line(&mut header).unwrap();
                if header.trim().is_empty() {
                    break;
                }
                if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let path = line.split_whitespace().nth(1).unwrap().to_owned();
            sent.send((path, serde_json::from_slice(&body).unwrap())).unwrap();
            let _ =
                (&stream).write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}");
        }
    });
    (host, received)
}

async fn here() -> (PostHog, mpsc::Receiver<(String, Value)>) {
    let (host, received) = posthog_here();
    (PostHog::new(&host, "phc_test", &Trust::default()), received)
}

#[test]
fn sends_a_batch_with_the_key_by_team_with_its_properties_and_time() {
    run(async {
        let (host, received) = posthog_here();
        let posthog = PostHog::new(&format!("{host}/"), "phc_test", &Trust::default());
        let event = weft_testkit::analytics::event("signed_in");
        posthog.capture(vec![event]).await.unwrap();
        let (path, body) = received.recv().unwrap();
        assert_eq!(path, "/batch/");
        assert_eq!(body["api_key"], "phc_test");
        let sent = &body["batch"][0];
        assert_eq!(
            (sent["event"].as_str(), sent["distinct_id"].as_str()),
            (Some("signed_in"), Some("weft-contract"))
        );
        assert_eq!(sent["properties"]["utm_source"], "x");
        assert_eq!(sent["properties"]["took_ms"], 12, "a number, or PostHog has no slowest twentieth of it");
        assert_eq!(sent["timestamp"], "1970-01-01T00:00:01.000Z");
    });
}

#[test]
fn says_when_posthog_is_out_of_reach() {
    run(async {
        let closed = weft_testkit::closed_port();
        let posthog = PostHog::new(&format!("http://{}", closed.address()), "phc_test", &Trust::default());
        let refused = posthog.capture(vec![weft_testkit::analytics::event("x")]).await;
        assert!(matches!(refused, Err(AnalyticsError::Unavailable(_))), "{refused:?}");
    });
}

#[test]
fn gives_up_on_a_posthog_that_takes_the_batch_and_never_answers() {
    run(async {
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = silent.local_addr().unwrap();
        let posthog = PostHog::new(&format!("http://{address}"), "phc_test", &Trust::default())
            .with_limit(Duration::from_millis(300));
        let limit = Limit::of(Duration::from_secs(5));
        let refused = posthog.capture(vec![weft_testkit::analytics::event("x")]).await;
        assert!(matches!(refused, Err(AnalyticsError::Unavailable(_))), "{refused:?}");
        assert!(!limit.is_over(), "waited {:?}", limit.ran());
        drop(silent);
    });
}

weft_testkit::analytics_contract!(async here(), run);

#[test]
fn never_follows_a_redirect_off_its_host() {
    run(async {
        let vendor = weft_testkit::redirect::Redirecting::start();
        let sent = PostHog::new(&vendor.url, "phc_key", &Trust::default())
            .capture(vec![weft_testkit::analytics::event("signed_in")])
            .await;
        assert!(sent.is_err(), "{sent:?}");
        vendor.assert_nothing_followed();
    });
}

#[test]
fn labels_every_event_as_wefts_control_plane() {
    run(async {
        let (posthog, received) = here().await;
        posthog.capture(vec![weft_testkit::analytics::event("signed_in")]).await.unwrap();
        let (_, body) = received.recv().unwrap();
        let properties = &body["batch"][0]["properties"];
        assert_eq!(properties["source"], "weft-backend");
        assert_eq!(properties["app"], "weft");
        assert_eq!(properties["product"], "weft");
    });
}

#[test]
fn keeps_the_source_an_event_names_itself_and_sends_an_exception_list_as_a_list() {
    run(async {
        let (posthog, received) = here().await;
        let mut event = weft_testkit::analytics::event(EXCEPTION);
        event.properties.insert("source".to_owned(), FRONTEND.into());
        event.properties.insert(
            EXCEPTION_LIST.to_owned(),
            Property::outside(
                Outside::Exception,
                exception_list(
                    "TypeError",
                    "x is undefined",
                    false,
                    LANG_JAVASCRIPT,
                    &[("page", "/project/".to_owned())],
                ),
            ),
        );
        posthog.capture(vec![event]).await.unwrap();
        let (_, body) = received.recv().unwrap();
        let properties = &body["batch"][0]["properties"];
        assert_eq!(properties["source"], "weft-frontend");
        assert_eq!(properties["product"], "weft");
        let list = properties[EXCEPTION_LIST].as_array().expect("a list");
        assert_eq!(list[0]["type"], "TypeError");
        assert_eq!(list[0]["value"], "x is undefined");
        assert_eq!(list[0]["stacktrace"]["frames"][0]["filename"], "/project/");
        assert_cymbal_custom_frames(&list[0]["stacktrace"]["frames"], LANG_JAVASCRIPT);
    });
}

#[test]
fn sends_a_batch_on_this_thread_for_a_process_about_to_die() {
    let (host, received) = posthog_here();
    let mut event = weft_testkit::analytics::event(EXCEPTION);
    event.properties.insert(
        EXCEPTION_LIST.to_owned(),
        Property::outside(
            Outside::Exception,
            exception_list("panic", "boom", false, LANG_RUST, &[("panic", "main.rs:1".to_owned())]),
        ),
    );
    assert!(
        PostHog::new(&host, "phc_test", &Trust::default()).send_blocking(&[event], Duration::from_secs(5))
    );
    let (path, body) = received.recv().unwrap();
    assert_eq!(path, "/batch/");
    assert_eq!(body["batch"][0]["properties"]["source"], "weft-backend");
    assert_eq!(body["batch"][0]["properties"][EXCEPTION_LIST][0]["value"], "boom");
    assert_cymbal_custom_frames(
        &body["batch"][0]["properties"][EXCEPTION_LIST][0]["stacktrace"]["frames"],
        LANG_RUST,
    );

    let closed = weft_testkit::closed_port();
    let refused = PostHog::new(&format!("http://{}", closed.address()), "phc_test", &Trust::default())
        .send_blocking(&[weft_testkit::analytics::event("x")], Duration::from_millis(300));
    assert!(!refused);
}

#[test]
fn every_custom_frame_carries_platform_lang_and_function_for_cymbal() {
    for (lang, label) in [(LANG_RUST, "panic"), (LANG_JAVASCRIPT, "page")] {
        let list: Value = serde_json::from_str(&exception_list(
            "Error",
            "boom",
            true,
            lang,
            &[(label, "at.rs:1".to_owned())],
        ))
        .unwrap();
        assert_cymbal_custom_frames(&list[0]["stacktrace"]["frames"], lang);
    }
}

/// PostHog Cymbal rejects `$exception` events whose `platform: "custom"` frames omit `lang`.
fn assert_cymbal_custom_frames(frames: &Value, lang: &str) {
    let frames = frames.as_array().expect("frames");
    assert!(!frames.is_empty(), "expected at least one frame");
    for frame in frames {
        assert_eq!(frame["platform"], "custom", "{frame}");
        let got = frame["lang"].as_str().unwrap_or_default();
        assert!(!got.is_empty(), "lang must be non-empty: {frame}");
        assert_eq!(got, lang, "{frame}");
        assert!(frame["function"].as_str().is_some_and(|f| !f.is_empty()), "{frame}");
    }
}
