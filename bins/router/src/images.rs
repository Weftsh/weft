//! `/_vercel/image` (decision 0022): a deployment's own images, and those its remote patterns allow (decision
//! 0026), resized to one of its widths and sent in WebP to browsers that take it, as Vercel's image
//! optimisation does for a deployment whose `vercel.json` has `images`. Each result is kept beside the
//! builds, per revision (`kept_images`), so it is made once, and made in its turn (`image_work`).
//!
//! An image of the deployment's own is asked for as its visitor would ask for it, of the build's own routes: one its
//! redirects, its statuses or its middleware keep from a visitor is kept from them here too.

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use weft_adapter_crypto::RandomTokens;
use weft_domain::{
    CanonicalPath, ImageFormat, ImageSettings, ImageSource, RemoteUrl, answers_in_webp, image_request,
};
use weft_ports::{ImageError, Tokens};

use crate::admitted::{Admitted, Head};
use crate::gzip::FromFile;
use crate::image_work::{Place, To};
use crate::kept_images::kept;
use crate::origin_form::OriginForm;
use crate::output::Judged;
use crate::page_body::{self, Read};
use crate::percent::{self, Malformed};
use crate::proxy::plain as text;
use crate::remote_images::{self, LARGEST};
use crate::routed;
use crate::serve::Target;
use crate::state::{Compiled, RouterState};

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

/// An image of the deployment's own, its file open and not yet read.
struct Own {
    file: FromFile,
    /// What the build says it is.
    kind: Option<HeaderValue>,
    body: Body,
    /// Whether the build's middleware let this visitor have it, who may be one of few.
    judged: bool,
}

impl Own {
    /// Whether it is one Weft makes no smaller: an SVG, a GIF, one too large to hold.
    fn stays(&self) -> bool {
        let kind = self.kind.as_ref().map_or(&[][..], HeaderValue::as_bytes);
        let read = [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::Webp];
        let read = read.iter().any(|format| kind.starts_with(format.content_type().as_bytes()));
        usize::try_from(self.file.len).map_or(true, |len| len > LARGEST) || (is_image(kind) && !read)
    }
}

fn is_image(kind: &[u8]) -> bool {
    kind.starts_with(b"image/")
}

/// The deployment's own image at `path`, as its build answers whoever asked with `head` when they ask for it there.
async fn own(target: &Target<'_>, compiled: &Compiled, path: &str, head: &Head) -> Result<Own, Response> {
    let missing = |status| text(status, "No such image in this deployment.");
    let Some(path) = OriginForm::new(CanonicalPath::of(path).as_str()) else {
        return Err(missing(StatusCode::NOT_FOUND));
    };
    // The image itself, never `304` or a compressed copy.
    let whole = |name: &str| header::ACCEPT_ENCODING != name && header::IF_NONE_MATCH != name;
    let asked = head.clone().passing(whole).request(Method::GET, path.alone()).marked(OnlyFiles);
    let mut answered = routed::answer(target, compiled, asked).await.0;
    let file = answered.extensions_mut().remove::<FromFile>().filter(|_| answered.status() == StatusCode::OK);
    let Some(file) = file else {
        return Err(match answered.status() {
            // The app its middleware runs in is waking, or down.
            status if status.is_server_error() => answered,
            status if status.is_client_error() => missing(status),
            _ => missing(StatusCode::NOT_FOUND),
        });
    };
    let judged = answered.extensions().get::<Judged>().is_some();
    let (parts, body) = answered.into_parts();
    Ok(Own { file, kind: parts.headers.get(header::CONTENT_TYPE).cloned(), body, judged })
}

/// An image Weft makes no smaller, or cannot now, as the deployment has it; nothing else, for nothing but images is
/// this route's to serve. One the middleware let through for its visitor (`judged`) is kept by no cache others share.
fn as_it_is(kind: Option<HeaderValue>, body: Body, judged: bool) -> Response {
    let Some(kind) = kind.filter(|kind| is_image(kind.as_bytes())) else {
        return text(StatusCode::BAD_REQUEST, "url names no image in this deployment.");
    };
    let mut response = ([(header::CONTENT_TYPE, kind)], body).into_response();
    if judged {
        let mine = HeaderValue::from_static("private, no-store");
        response.headers_mut().insert(header::CACHE_CONTROL, mine);
    }
    response
}

/// The answer when other images take every turn for too long: the deployment's own image as large as it is, which its
/// visitor may have at its own path anyway, and another host's in a while.
fn busy(source: Source) -> Response {
    match source {
        Source::Own(own) if own.kind.as_ref().is_some_and(|kind| is_image(kind.as_bytes())) => {
            as_it_is(own.kind, own.body, own.judged)
        }
        _ => remote_images::in_a_while(),
    }
}

/// What an image is made from.
enum Source {
    Own(Own),
    Remote(RemoteUrl),
}

/// An image a visitor may have: what to make it into, where it is kept, and how it is sent.
struct Wanted {
    width: u32,
    quality: u8,
    webp: bool,
    place: Place,
    how: Kept,
}

/// How long an image is kept, and by whom.
#[derive(Clone, Copy)]
struct Kept {
    ttl: u64,
    /// By its visitor's own browser alone, never by a cache others share.
    private: bool,
}

fn image(format: ImageFormat, body: Body, Kept { ttl, private }: Kept) -> Response {
    let mut response = ([(header::CONTENT_TYPE, format.content_type())], body).into_response();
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
    let (state, uri, head) = (target.state, request.uri(), request.head());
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
    // Named by what it is, never by how it was asked for: one image has one name however its path is written.
    let (source, name) = match asked.source {
        ImageSource::Local(path) => match own(target, compiled, &path, &head).await {
            Ok(own) if own.stays() => return as_it_is(own.kind, own.body, own.judged),
            Ok(own) => {
                let name = format!("{}\n{}", own.file.name.display(), own.file.len);
                (Source::Own(own), name)
            }
            Err(refused) => return refused,
        },
        ImageSource::Remote(url) => {
            let name = url.to_url();
            (Source::Remote(url), name)
        }
    };
    let accept = request.headers().get(header::ACCEPT).and_then(|a| a.to_str().ok()).unwrap_or_default();
    let webp = answers_in_webp(settings, accept);
    // WebP is written lossless, whatever quality was asked for.
    let look = if webp { "webp".to_owned() } else { format!("q{}", asked.quality) };
    let digest = RandomTokens.digest(&format!("{name}\n{}\n{look}", asked.width)).replace(':', "-");
    let folder = state.data_dir().join("image-cache");
    let revision = folder.join(&target.route.project).join(&target.route.revision);
    let place =
        Place { file: revision.join(format!("{digest}.{}", if webp { "webp" } else { "own" })), folder };
    let ttl = settings.minimum_cache_ttl.map_or(DEFAULT_TTL_SECONDS, |ttl| ttl.as_secs());
    let how = Kept { ttl, private: matches!(&source, Source::Own(own) if own.judged) };
    if let Some((format, body)) = kept(&place.file).await {
        return image(format, Body::new(body), how);
    }
    // One request makes an image: whoever else asks for it meanwhile is given what it kept.
    let one = tokio::time::timeout(state.images.wait, state.pages.wait_turn(&place.file)).await;
    let Ok(_one) = one else { return busy(source) };
    if let Some((format, body)) = kept(&place.file).await {
        return image(format, Body::new(body), how);
    }
    made(state, Wanted { width: asked.width, quality: asked.quality, webp, place, how }, source).await
}

/// The image `wanted`, made from `source` once there is a turn to make it, and kept.
async fn made(state: &RouterState, wanted: Wanted, source: Source) -> Response {
    let Wanted { width, quality, webp, place, how } = wanted;
    let url = if let Source::Remote(url) = &source { Some(url.clone()) } else { None };
    let original = match &url {
        Some(url) => match remote_images::original(state, &place, url).await {
            Ok(original) => Some(original),
            Err(refused) => return refused,
        },
        None => None,
    };
    let Some(turn) = state.images.turn().await else { return busy(source) };
    let (bytes, own) = match (source, original) {
        (Source::Own(own), _) => match page_body::read(None, own.body, LARGEST).await {
            Read::Whole(bytes) => (Some(bytes), Some(own.kind)),
            Read::Larger(body) => return as_it_is(own.kind, body, own.judged),
            Read::CutOff => (None, None),
        },
        (Source::Remote(_), Some(original)) => (original.read().await, None),
        (Source::Remote(_), None) => (None, None),
    };
    let Some(bytes) = bytes else {
        return text(StatusCode::NOT_FOUND, "This image was taken away as it was read. Try again.");
    };
    let Some(format) = ImageFormat::sniff(&bytes) else {
        return match own {
            // The deployment's own goes out as it is.
            Some(kind) => as_it_is(kind, Body::from(bytes), how.private),
            // Another host's never does: whatever it is would be served from this deployment's own address.
            None => {
                text(StatusCode::BAD_REQUEST, "Only PNG, JPEG and WebP images are taken from other hosts.")
            }
        };
    };
    let to = To { width, quality, format: if webp { ImageFormat::Webp } else { format } };
    match state.images.make(turn, bytes, to, place.clone()).await {
        Ok(Some(bytes)) => image(to.format, Body::from(bytes), how),
        Ok(None) => match kept(&place.file).await {
            Some((format, body)) => image(format, Body::new(body), how),
            None => text(StatusCode::INTERNAL_SERVER_ERROR, "The image could not be optimised."),
        },
        Err(ImageError::NotAnImage(reason)) => {
            text(StatusCode::BAD_REQUEST, &format!("This is not an image Weft can optimise: {reason}"))
        }
        Err(error) => text(StatusCode::INTERNAL_SERVER_ERROR, &error.to_string()),
    }
}

#[cfg(test)]
#[path = "images_tests.rs"]
mod tests;
