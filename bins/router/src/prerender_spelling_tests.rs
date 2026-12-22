//! What is rendered to be kept, and what it is kept by, are one reading of the request: whoever asks first, and however
//! they write it, the next visitor is sent the page of the path and query they asked for.

use weft_domain::Prerender;

use super::tests::{Host, TOKEN, digest, expiring, host, send, server};

/// The path and query of each render, in turn.
fn asked(host: &Host) -> Vec<String> {
    host.asked.lock().unwrap().iter().map(|(_, uri, _)| uri.clone()).collect()
}

#[tokio::test]
async fn renders_the_page_of_a_path_whichever_spelling_of_it_is_asked_first() {
    let (upstream, host) = host().await;
    let (_dir, _clock, state) = server(&upstream, &[("blog", expiring(60))]);
    assert_eq!(send(&state, "GET", "//blog", &[]).await.said(), ("MISS", "render 1 of blog"));
    for path in ["/blog", "/%62log", "/x/../blog", "/./blog"] {
        assert_eq!(send(&state, "GET", path, &[]).await.said(), ("HIT", "render 1 of blog"), "{path}");
    }
    assert_eq!(asked(&host), ["/blog"], "the function is told the path, not how the first visitor wrote it");
}

/// `/blog/` reaches the function of `/blog`, which may answer it otherwise: with a redirect, say.
#[tokio::test]
async fn keeps_the_answer_of_each_path_that_reaches_a_function_and_a_revalidation_reaches_them_all() {
    let (upstream, host) = host().await;
    let prerender = Prerender { bypass_digest: Some(digest(TOKEN)), ..expiring(3_600) };
    let (_dir, _clock, state) = server(&upstream, &[("blog", prerender)]);
    assert_eq!(send(&state, "GET", "/blog/", &[]).await.said(), ("MISS", "render 1 of blog"));
    assert_eq!(send(&state, "GET", "/blog", &[]).await.said(), ("MISS", "render 2 of blog"));
    assert_eq!(send(&state, "GET", "/blog/", &[]).await.said(), ("HIT", "render 1 of blog"));
    assert_eq!(asked(&host), ["/blog/", "/blog"]);
    let revalidated = send(&state, "GET", "/blog", &[("x-prerender-revalidate", TOKEN)]).await;
    assert_eq!(revalidated.said(), ("REVALIDATED", "render 3 of blog"));
    assert_eq!(send(&state, "GET", "/blog", &[]).await.said(), ("HIT", "render 3 of blog"));
    assert_eq!(send(&state, "GET", "/blog/", &[]).await.said(), ("STALE", "render 1 of blog"));
}

#[tokio::test]
async fn renders_a_page_with_the_query_it_is_kept_by() {
    let (upstream, host) = host().await;
    let (_dir, _clock, state) =
        server(&upstream, &[("blog", Prerender { pass_query: true, ..expiring(60) })]);
    assert_eq!(
        send(&state, "GET", "/blog?tag=b&page=1&tag=a", &[]).await.said(),
        ("MISS", "render 1 of blog")
    );
    assert_eq!(
        send(&state, "GET", "/blog?page=1&tag=b&tag=a", &[]).await.said(),
        ("HIT", "render 1 of blog")
    );
    let other = send(&state, "GET", "/blog?page=1&tag=a&tag=b", &[]).await;
    assert_eq!(
        other.said(),
        ("MISS", "render 2 of blog"),
        "a function that reads the first `tag` answers another page"
    );
    assert_eq!(asked(&host), ["/blog?page=1&tag=b&tag=a", "/blog?page=1&tag=a&tag=b"]);
}
