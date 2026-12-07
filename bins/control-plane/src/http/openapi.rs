//! The API's OpenAPI document (decision 0110), made once from the contract and served to anyone at
//! `/v1/openapi.json`: it says nothing the repository does not, and a client generator needs no token to read it.

use std::sync::LazyLock;

use axum::http::header;
use axum::response::IntoResponse;

static DOCUMENT: LazyLock<String> = LazyLock::new(weft_contracts::openapi::written);

pub(super) async fn serve() -> impl IntoResponse {
    let headers =
        [(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "public, max-age=300")];
    (headers, DOCUMENT.as_str())
}
