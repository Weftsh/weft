//! `images.feature`: /_vercel/image through the router on the connected server, with the image crate.

use cucumber::{given, then, when};
use http_body_util::BodyExt;
use tower::ServiceExt;

use crate::world::Weft;

/// An 8 by 4 PNG, in base64, which the build decodes into `public/photo.png`.
const PHOTO: &str = "iVBORw0KGgoAAAANSUhEUgAAAAgAAAAECAIAAAA8r+mnAAAAFElEQVR4nGP4z8AAR0jM/wzUkwAAOn4f4QhCQp4AAAAASUVORK5CYII=";

#[given(regex = r"^the repository (\S+) has a photo, and this vercel.json:$")]
fn a_photo_and_config(world: &mut Weft, step: &cucumber::gherkin::Step, repo: String) {
    let config = step.docstring.clone().expect("the step needs the file as a docstring");
    world.repository =
        Some((repo, vec![("vercel.json".to_owned(), config), ("photo.b64".to_owned(), PHOTO.to_owned())]));
}

#[when(regex = r#"^a browser asks the router for "([^"]+)" taking "([^"]+)"$"#)]
async fn asks_for(world: &mut Weft, target: String, accept: String) {
    let target = super::hosts::scoped_url(world, &target).await;
    let (host, path) = target.split_once('/').map(|(h, p)| (h.to_owned(), format!("/{p}"))).unwrap();
    let request = axum::http::Request::builder()
        .uri(path)
        .header("host", host)
        .header("accept", accept)
        .body(axum::body::Body::empty())
        .unwrap();
    let app = weft_router::router(world.router_state.clone().expect("no server is connected"));
    let response = app.oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    let kind =
        response.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
    let body = response.into_body().collect().await.unwrap().to_bytes().to_vec();
    world.image = Some((status, kind, body));
}

#[then(regex = r"^it gets an (\S+) image (\d+) pixels wide$")]
fn gets_an_image(world: &mut Weft, kind: String, width: u32) {
    let (status, got, body) = world.image.clone().expect("nothing was asked for");
    assert_eq!((status, got.as_str()), (200, kind.as_str()), "{}", String::from_utf8_lossy(&body));
    let image = image::load_from_memory(&body).expect("not an image");
    assert_eq!(image.width(), width);
}

#[then(regex = r#"^the router answers (\d+), saying "([^"]+)"$"#)]
fn refused(world: &mut Weft, status: u16, text: String) {
    let (got, _, body) = world.image.clone().expect("nothing was asked for");
    let body = String::from_utf8_lossy(&body).into_owned();
    assert!(got == status && body.contains(&text), "{got}: {body}");
}
