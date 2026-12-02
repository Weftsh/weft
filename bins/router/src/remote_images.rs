//! Remote images for `/_vercel/image` (decision 0026): the original fetched once per revision through the
//! `ImageFetcher` port, which reaches only public addresses, and kept beside the optimised copies.

use std::future::Future;
use std::pin::Pin;

use axum::http::StatusCode;
use axum::response::Response;
use weft_adapter_crypto::RandomTokens;
use weft_contracts::HostRoute;
use weft_domain::RemoteUrl;
use weft_ports::{FetchError, ImageFetcher, Tokens};

use crate::proxy::plain as text;
use crate::state::RouterState;

/// The largest original fetched, as Vercel's optimiser takes.
const LARGEST: usize = 20 * 1024 * 1024;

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

/// The original at `url`: kept from an earlier request of this revision, or fetched now and kept.
pub(crate) async fn original(
    state: &RouterState,
    route: &HostRoute,
    url: &RemoteUrl,
) -> Result<Vec<u8>, Response> {
    let key = RandomTokens.digest(&url.to_url()).replace(':', "-");
    let kept = state
        .data_dir()
        .join("image-cache")
        .join(&route.project)
        .join(&route.revision)
        .join(format!("remote-{key}.src"));
    if let Ok(bytes) = tokio::fs::read(&kept).await {
        return Ok(bytes);
    }
    let Some(fetcher) = &state.fetcher else {
        return Err(text(StatusCode::BAD_GATEWAY, "This router fetches no remote images."));
    };
    let bytes = fetcher.fetch_boxed(url, LARGEST).await.map_err(|error| {
        let status = match error {
            FetchError::Private(_) => StatusCode::FORBIDDEN,
            _ => StatusCode::BAD_GATEWAY,
        };
        text(status, &format!("The remote image could not be used: {error}"))
    })?;
    // A copy that cannot be kept only means the next request fetches it again.
    if let Some(dir) = kept.parent() {
        let temp = kept.with_extension("tmp");
        let stored = tokio::fs::create_dir_all(dir).await.is_ok()
            && tokio::fs::write(&temp, &bytes).await.is_ok()
            && tokio::fs::rename(&temp, &kept).await.is_ok();
        if !stored {
            eprintln!("cannot keep the remote image in {}", kept.display());
        }
    }
    Ok(bytes)
}
