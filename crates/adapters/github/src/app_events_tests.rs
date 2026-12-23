//! The events the App is subscribed to, read from GitHub's answer about the App itself.

use super::*;

/// What asking for the App's events failed with, in words.
async fn failure(app: &Hosted) -> String {
    app.events().await.expect_err("GitHub named no events").to_string()
}

#[test]
fn refuses_an_answer_without_a_list_of_events_and_never_reads_it_as_none() {
    run(async {
        let (app, ()) = make().await;
        for odd in [Value::Null, json!("push"), json!({ "push": true }), json!([1])] {
            app.hub.lock().unwrap().events = odd.clone();
            let why = failure(&app).await;
            assert!(why.contains("GitHub sent no list of the App's events"), "{odd}: {why}");
        }
        app.subscribe(&[]);
        assert!(app.events().await.unwrap().is_empty(), "a list with nothing in it is none");
    });
}

#[test]
fn says_the_apps_key_is_wrong_and_shows_neither_it_nor_its_jwt() {
    run(async {
        let key = openssl_key(true);
        let (app, ()) = make_with(&key).await;
        app.subscribe(&["push"]);
        let why = failure(&app).await;
        assert!(why.contains("refused the App's own key") && why.contains("WEFT_GITHUB_APP_KEY"), "{why}");
        let asked_as = app.hub.lock().unwrap().asked_as.clone();
        let [sent] = &asked_as[..] else { panic!("asked once: {}", asked_as.len()) };
        let jwt = sent.strip_prefix("Bearer ").unwrap();
        assert!(jwt.split('.').all(|part| !why.contains(part)), "{why}");
        assert!(key.lines().all(|line| !why.contains(line)), "{why}");
    });
}

#[test]
fn says_that_github_knows_no_such_app_rather_than_no_such_installation() {
    run(async {
        let nothing = Router::new();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, nothing).await });
        let app = GitHubAppClient::at(APP_ID, "weft-test", the_apps_key(), &base, &base).unwrap();
        let answer = app.events().await;
        assert!(
            matches!(&answer, Err(GitHubError::Refused(why)) if why.contains("WEFT_GITHUB_APP_ID")),
            "{answer:?}"
        );
    });
}
