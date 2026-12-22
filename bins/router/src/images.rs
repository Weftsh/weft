//! `/_vercel/image` (decision 0022): a deployment's own images, and those its remote patterns allow (decision
//! 0026), resized to one of its widths and sent in WebP to browsers that take it, as Vercel's image
//! optimisation does for a deployment whose `vercel.json` has `images`. Each result is kept beside the
//! builds, per revision, so it is made once.
//!
//! An image of the deployment's own is asked for as its visitor would ask for it, of the build's own routes: one its
//! redirects, its statuses or its middleware keep from a visitor is kept from them here too.

use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use weft_adapter_crypto::RandomTokens;
use weft_domain::{CanonicalPath, ImageFormat, ImageSettings, ImageSource, answer_format, image_request};
use weft_ports::{ImageError, Tokens};

use crate::admitted::{Admitted, Head};
use crate::gzip::FromFile;
use crate::origin_form::OriginForm;
use crate::output::Judged;
use crate::page_body::{self, Read};
use crate::percent::{self, Malformed};
use crate::proxy::plain as text;
use crate::remote_images::{self, LARGEST};
use crate::serve::Target;
use crate::state::Compiled;
use crate::{routed, whole};

/// Where browsers ask for an optimised image.
pub(crate) const IMAGE_PATH: &str = "/_vercel/image";

/// How long browsers keep one when the deployment names no `minimumCacheTTL`.
const DEFAULT_TTL_SECONDS: u64 = 60;

/// A parameter of an image request, refused when an escape in it is malformed: the router must not guess at a URL
/// to fetch or a width to make.
pub fn parameter(uri: &Uri, name: &str) -> Option<String> {
    percent::parameter(uri, name, Malformed::Refuse)
}

/// On a request asking a build only for a file of its own, whose app is asked for nothing.
#[derive(Clone, Copy)]
struct OnlyFiles;

/// Whether `request` is for a file of the build's own or for nothing (`OnlyFiles`).
pub(crate) fn only_files(request: &Request) -> bool {
    request.extensions().get::<OnlyFiles>().is_some()
}

/// An image to make smaller.
struct Source {
    bytes: Vec<u8>,
    /// What the build says it is; nothing for another host's, whose word is not taken.
    kind: Option<HeaderValue>,
    /// Whether the build's middleware let this visitor have it, who may be one of few.
    judged: bool,
}

/// The deployment's own image at `path`, as its build answers whoever asked with `head` when they ask for it there.
async fn own(target: &Target<'_>, compiled: &Compiled, path: &str, head: &Head) -> Result<Source, Response> {
    let missing = |status| text(status, "No such image in this deployment.");
    let Some(path) = OriginForm::new(CanonicalPath::of(path).as_str()) else {
        return Err(missing(StatusCode::NOT_FOUND));
    };
    // The image itself, never `304` or a compressed copy.
    let whole = |name: &str| header::ACCEPT_ENCODING != name && header::IF_NONE_MATCH != name;
    let asked = head.clone().passing(whole).request(Method::GET, path.alone()).marked(OnlyFiles);
    let answered = routed::answer(target, compiled, asked).await.0;
    if answered.status() != StatusCode::OK || answered.extensions().get::<FromFile>().is_none() {
        return Err(match answered.status() {
            // The app its middleware runs in is waking, or down.
            status if status.is_server_error() => answered,
            status if status.is_client_error() => missing(status),
            _ => missing(StatusCode::NOT_FOUND),
        });
    }
    let judged = answered.extensions().get::<Judged>().is_some();
    let (parts, body) = answered.into_parts();
    let kind = parts.headers.get(header::CONTENT_TYPE).cloned();
    match page_body::read(parts.headers.get(header::CONTENT_LENGTH), body, LARGEST).await {
        Read::Whole(bytes) => Ok(Source { bytes, kind, judged }),
        // Too large to make smaller: as it is.
        Read::Larger(body) => Err(as_it_is(kind, body)),
        Read::CutOff => Err(missing(StatusCode::NOT_FOUND)),
    }
}

/// An image Weft makes no smaller (an SVG, a GIF, one too large) as the deployment has it; nothing else, for nothing
/// but images is this route's to serve.
fn as_it_is(kind: Option<HeaderValue>, body: Body) -> Response {
    match kind.filter(|kind| kind.as_bytes().starts_with(b"image/")) {
        Some(kind) => ([(header::CONTENT_TYPE, kind)], body).into_response(),
        None => text(StatusCode::BAD_REQUEST, "url names no image in this deployment."),
    }
}

/// How an image is sent: in which format, and kept by whom for how long.
#[derive(Clone, Copy)]
struct Sent {
    format: ImageFormat,
    ttl: u64,
    /// Kept by its visitor's own browser alone, never by a cache others share.
    private: bool,
}

fn image(bytes: Vec<u8>, Sent { format, ttl, private }: Sent) -> Response {
    let mut response = ([(header::CONTENT_TYPE, format.content_type())], bytes).into_response();
    let headers = response.headers_mut();
    let whose = if private { "private" } else { "public" };
    if let Ok(value) = HeaderValue::try_from(format!("{whose}, max-age={ttl}, must-revalidate")) {
        headers.insert(header::CACHE_CONTROL, value);
    }
    headers.insert(header::VARY, HeaderValue::from_static("Accept"));
    response
}

pub(crate) async fn answer(
    target: &Target<'_>,
    compiled: &Compiled,
    settings: &ImageSettings,
    request: Admitted,
) -> Response {
    let (state, route, uri, head) = (target.state, target.route, request.uri(), request.head());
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
    let source = match &asked.source {
        ImageSource::Local(path) => {
            own(target, compiled, path, &head).await.map(|source| (source, path.clone()))
        }
        ImageSource::Remote(url) => remote_images::original(state, route, url)
            .await
            .map(|bytes| (Source { bytes, kind: None, judged: false }, url.to_url())),
    };
    let (source, named) = match source {
        Ok(source) => source,
        Err(answered) => return answered,
    };
    let Some(own) = ImageFormat::sniff(&source.bytes) else {
        return match source.kind {
            // The deployment's own SVG, GIF and the rest go out as they are.
            Some(kind) => as_it_is(Some(kind), Body::from(source.bytes)),
            // Another host's never do: whatever it is would be served from this deployment's own address.
            None => {
                text(StatusCode::BAD_REQUEST, "Only PNG, JPEG and WebP images are taken from other hosts.")
            }
        };
    };
    let accept = request.headers().get(header::ACCEPT).and_then(|a| a.to_str().ok()).unwrap_or_default();
    let format = answer_format(settings, accept, own);
    let ttl = settings.minimum_cache_ttl.map_or(DEFAULT_TTL_SECONDS, |ttl| ttl.as_secs());
    let sent = Sent { format, ttl, private: source.judged };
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
        return image(bytes, sent);
    }
    let optimizer = Arc::clone(&state.images);
    let (source, width, quality) = (source.bytes, asked.width, asked.quality);
    let made = tokio::task::spawn_blocking(move || optimizer.optimize(&source, width, quality, format)).await;
    match made {
        Ok(Ok(bytes)) => {
            // A cache that cannot be written only means the next request makes it again.
            if !whole::keep(cached.clone(), &bytes).await {
                eprintln!("cannot keep the optimised image in {}", cached.display());
            }
            image(bytes, sent)
        }
        Ok(Err(ImageError::NotAnImage(reason))) => {
            text(StatusCode::BAD_REQUEST, &format!("This is not an image Weft can optimise: {reason}"))
        }
        Ok(Err(error)) => text(StatusCode::INTERNAL_SERVER_ERROR, &error.to_string()),
        Err(_) => text(StatusCode::INTERNAL_SERVER_ERROR, "The image could not be optimised."),
    }
}

#[cfg(test)]
#[path = "images_tests.rs"]
mod tests;
