//! Remote images for `/_vercel/image` (decision 0026): the original fetched once per revision through the
//! `ImageFetcher` port, which reaches only public addresses, and kept beside the optimised copies.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use weft_adapter_crypto::RandomTokens;
use weft_domain::RemoteUrl;
use weft_ports::{FetchError, ImageFetcher, Tokens};

use crate::image_work::Place;
use crate::proxy::plain as text;
use crate::state::RouterState;

/// The largest original made smaller, as Vercel's optimiser takes.
pub(crate) const LARGEST: usize = 20 * 1024 * 1024;

/// `ImageFetcher` with a boxed future, so the router can hold any fetcher.
pub(crate) trait FetchImages: Send + Sync {
    fn fetch_boxed<'a>(
        &'a self,
        url: &'a RemoteUrl,
        limit: usize,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, FetchError>> + Send + 'a>>;
}

impl<T: ImageFetcher> FetchImages for T {
    fn fetch_boxed<'a>(
        &'a self,
        url: &'a RemoteUrl,
        limit: usize,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, FetchError>> + Send + 'a>> {
        Box::pin(self.fetch(url, limit))
    }
}

/// An original fetched for an image: in the file it is kept in, or its bytes where it could not be kept.
pub(crate) enum Original {
    Kept(PathBuf),
    Held(Vec<u8>),
}

impl Original {
    /// Its bytes; none if it has been let go since.
    pub(crate) async fn read(self) -> Option<Vec<u8>> {
        match self {
            Self::Kept(file) => tokio::fs::read(file).await.ok(),
            Self::Held(bytes) => Some(bytes),
        }
    }
}

/// The original at `url`, which an image kept in `place` is made from: kept beside it by an earlier request of this
/// revision, or fetched now and kept.
pub(crate) async fn original(
    state: &RouterState,
    place: &Place,
    url: &RemoteUrl,
) -> Result<Original, Response> {
    let key = RandomTokens.digest(&url.to_url()).replace(':', "-");
    let place =
        Place { file: place.file.with_file_name(format!("remote-{key}.src")), folder: place.folder.clone() };
    // One request fetches it: the others who want it at another width meanwhile read what that one kept.
    let one = tokio::time::timeout(state.images.wait, state.pages.wait_turn(&place.file)).await;
    let Ok(_one) = one else { return Err(in_a_while()) };
    if tokio::fs::try_exists(&place.file).await.unwrap_or_default() {
        return Ok(Original::Kept(place.file));
    }
    let Some(fetcher) = &state.fetcher else {
        return Err(text(StatusCode::BAD_GATEWAY, "This router fetches no remote images."));
    };
    let Some(fetched) = state.images.fetching(fetcher.fetch_boxed(url, LARGEST)).await else {
        return Err(in_a_while());
    };
    let bytes = fetched.map_err(|error| {
        let status = match error {
            FetchError::Private(_) => StatusCode::FORBIDDEN,
            _ => StatusCode::BAD_GATEWAY,
        };
        text(status, &format!("The remote image could not be used: {error}"))
    })?;
    // A copy that cannot be kept only means the next request fetches it again.
    Ok(state.images.keep(bytes, place.clone()).await.map_or(Original::Kept(place.file), Original::Held))
}

/// The answer to one request too many at once.
pub(crate) fn in_a_while() -> Response {
    let busy = "This server is making as many images as it can. Try again in a moment.";
    let mut response = text(StatusCode::SERVICE_UNAVAILABLE, busy);
    response.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from_static("5"));
    response
}
