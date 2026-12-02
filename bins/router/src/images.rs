//! `/_vercel/image` (decision 0022): a deployment's own images, and those its remote patterns allow (decision
//! 0026), resized to one of its widths and sent in WebP to browsers that take it, as Vercel's image
//! optimisation does for a deployment whose `vercel.json` has `images`. Each result is kept beside the
//! builds, per revision, so it is made once.

use std::path::PathBuf;
use std::sync::Arc;

use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use weft_adapter_crypto::RandomTokens;
use weft_contracts::HostRoute;
use weft_domain::{ImageFormat, ImageSettings, ImageSource, answer_format, image_request};
use weft_ports::{ImageError, Tokens};

use crate::files::{self, Site};
use crate::proxy::plain as text;
use crate::remote_images;
use crate::state::RouterState;

/// Where browsers ask for an optimised image.
pub(crate) const IMAGE_PATH: &str = "/_vercel/image";

/// How long browsers keep one when the deployment names no `minimumCacheTTL`.
const DEFAULT_TTL_SECONDS: u64 = 60;

fn parameter(uri: &Uri, name: &str) -> Option<String> {
    let raw = uri.query()?.split('&').find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))?;
    let mut bytes = Vec::with_capacity(raw.len());
    let mut chars = raw.bytes();
    while let Some(b) = chars.next() {
        match b {
            b'%' => {
                let hex: Vec<u8> = chars.by_ref().take(2).collect();
                let value = std::str::from_utf8(&hex).ok().and_then(|h| u8::from_str_radix(h, 16).ok())?;
                bytes.push(value);
            }
            b'+' => bytes.push(b' '),
            other => bytes.push(other),
        }
    }
    String::from_utf8(bytes).ok()
}

fn image(bytes: Vec<u8>, format: ImageFormat, ttl: u64) -> Response {
    let mut response = ([(header::CONTENT_TYPE, format.content_type())], bytes).into_response();
    let headers = response.headers_mut();
    if let Ok(value) = HeaderValue::try_from(format!("public, max-age={ttl}, must-revalidate")) {
        headers.insert(header::CACHE_CONTROL, value);
    }
    headers.insert(header::VARY, HeaderValue::from_static("Accept"));
    response
}

pub(crate) async fn answer(
    state: &RouterState,
    route: &HostRoute,
    settings: &ImageSettings,
    site: Option<&Site>,
    uri: &Uri,
    headers: &HeaderMap,
) -> Response {
    let asked = image_request(
        settings,
        parameter(uri, "url").as_deref(),
        parameter(uri, "w").as_deref(),
        parameter(uri, "q").as_deref(),
    );
    let asked = match asked {
        Ok(asked) => asked,
        Err(reason) => return text(StatusCode::BAD_REQUEST, &reason.to_string()),
    };
    let (source, named, local_type) = match &asked.source {
        ImageSource::Local(path) => {
            let found = site.and_then(|site| site.resolve(path));
            let read = match &found {
                Some(found) => tokio::fs::read(found).await.ok(),
                None => None,
            };
            let (Some(found), Some(bytes)) = (found, read) else {
                return text(StatusCode::NOT_FOUND, "No such image in this deployment.");
            };
            (bytes, path.clone(), Some(files::content_type(&found)))
        }
        ImageSource::Remote(url) => match remote_images::original(state, route, url).await {
            Ok(bytes) => (bytes, url.to_url(), None),
            Err(refused) => return refused,
        },
    };
    let ttl = settings.minimum_cache_ttl.map_or(DEFAULT_TTL_SECONDS, |ttl| ttl.as_secs());
    let Some(own) = ImageFormat::sniff(&source) else {
        return match local_type {
            // The deployment's own SVG, GIF and the rest go out as they are.
            Some(kind) => ([(header::CONTENT_TYPE, kind)], source).into_response(),
            // Another host's never do: whatever it is would be served from this deployment's own address.
            None => {
                text(StatusCode::BAD_REQUEST, "Only PNG, JPEG and WebP images are taken from other hosts.")
            }
        };
    };
    let accept = headers.get(header::ACCEPT).and_then(|a| a.to_str().ok()).unwrap_or_default();
    let format = answer_format(settings, accept, own);
    let key = RandomTokens.digest(&format!(
        "{}?w={}&q={}&{}",
        named,
        asked.width,
        asked.quality,
        format.extension()
    ));
    let cached: PathBuf = state
        .data_dir()
        .join("image-cache")
        .join(&route.project)
        .join(&route.revision)
        .join(format!("{}.{}", key.replace(':', "-"), format.extension()));
    if let Ok(bytes) = tokio::fs::read(&cached).await {
        return image(bytes, format, ttl);
    }
    let optimizer = Arc::clone(&state.images);
    let (width, quality) = (asked.width, asked.quality);
    let made = tokio::task::spawn_blocking(move || optimizer.optimize(&source, width, quality, format)).await;
    match made {
        Ok(Ok(bytes)) => {
            // A cache that cannot be written only means the next request makes it again.
            if let Some(dir) = cached.parent() {
                let temp = cached.with_extension("tmp");
                let kept = tokio::fs::create_dir_all(dir).await.is_ok()
                    && tokio::fs::write(&temp, &bytes).await.is_ok()
                    && tokio::fs::rename(&temp, &cached).await.is_ok();
                if !kept {
                    eprintln!("cannot keep the optimised image in {}", cached.display());
                }
            }
            image(bytes, format, ttl)
        }
        Ok(Err(ImageError::NotAnImage(reason))) => {
            text(StatusCode::BAD_REQUEST, &format!("This is not an image Weft can optimise: {reason}"))
        }
        Ok(Err(error)) => text(StatusCode::INTERNAL_SERVER_ERROR, &error.to_string()),
        Err(_) => text(StatusCode::INTERNAL_SERVER_ERROR, "The image could not be optimised."),
    }
}
