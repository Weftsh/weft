//! The codes a browser carries back to a program on the person's machine, or to an AI product on the web, in an address its
//! history keeps: an MCP client's (decision 0161) and `weft login`'s (decision 0013); and what a browser keeps while
//! GitHub confirms who asks. Each is what it was given for, sealed, so it is read here alone, and is taken once.

use axum::http::StatusCode;
use serde::Serialize;
use serde::de::DeserializeOwned;
use weft_application::{Begun, IdempotencyError};
use weft_domain::{IdempotencyScope, base64url};

use crate::state::{AppState, Stores};

/// One kind of code. A code of one kind opens as no other, so what it is worth to one program it is not to another.
#[derive(Debug)]
pub(super) struct Codes {
    /// What it is sealed to.
    context: &'static str,
    /// The idempotency scope its use is kept under.
    used: fn() -> IdempotencyScope,
}

/// Its second kind said what the client was let do (decision 0241): a control plane from before there was anything to say
/// would read past it and hand out a token that does everything. Its third says whom it is for, a person or the demo. So a
/// code of one release never opens at another that knows less of it, nor the other way round: its client signs in again.
pub(super) const MCP: Codes =
    Codes { context: "mcp-authorization-code v3", used: IdempotencyScope::used_codes };
pub(super) const CLI: Codes = Codes { context: "cli-sign-in-code", used: IdempotencyScope::used_cli_codes };
/// What a person's yes to an MCP client's question is good for once (decision 0238).
pub(super) const CONFIRMS: Codes = Codes { context: "mcp-yes", used: IdempotencyScope::used_confirms };
/// What a person confirms at GitHub, which their browser keeps while it is there (decision 0013).
pub(super) const ASKED: Codes = Codes { context: "asked-at-github", used: IdempotencyScope::asked_at_github };
/// What they are answered once it was, until their browser takes it on. Its own use is not kept: the request was used, and
/// the code in it is taken once.
pub(super) const ANSWERED: Codes =
    Codes { context: "answered-after-github", used: IdempotencyScope::asked_at_github };

impl Codes {
    /// The code as the browser carries it: what it was given for, sealed, in base64url.
    pub(super) fn seal<S: Stores>(&self, state: &AppState<S>, given_for: &impl Serialize) -> String {
        let text = serde_json::to_string(given_for).unwrap_or_default();
        base64url::encode(&state.sealer.seal(&text, self.context))
    }

    /// What a code of this kind was given for; nothing for one this control plane did not make.
    pub(super) fn open<S: Stores, T: DeserializeOwned>(&self, state: &AppState<S>, code: &str) -> Option<T> {
        let text = state.sealer.open(&base64url::decode(code)?, self.context).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// Takes the code `nonce` names, as an idempotency key is taken: false for one taken before, whoever sent it, so a
    /// code somebody else sees is worth nothing once its program has used it.
    pub(super) async fn take<S: Stores>(
        &self,
        state: &AppState<S>,
        nonce: &str,
    ) -> Result<bool, IdempotencyError> {
        Ok(state.idempotency().begin(&(self.used)(), nonce, b"exchanged").await? == Begun::Run)
    }

    /// Keeps that it was used, and never what it was exchanged for; a `status` that is a failure of ours gives it back
    /// for another try, as a token made before it failed was handed to nobody.
    pub(super) async fn taken<S: Stores>(&self, state: &AppState<S>, nonce: &str, status: StatusCode) {
        let kept = state.idempotency();
        if let Err(error) = kept.finish(&(self.used)(), nonce, status.as_u16(), "exchanged", false).await {
            tracing::error!(kind = self.context, %error, "the use of a code could not be kept");
        }
    }

    /// Takes it and keeps at once that it was used, whatever comes of what it was for: false for one taken before.
    pub(super) async fn use_up<S: Stores>(
        &self,
        state: &AppState<S>,
        nonce: &str,
    ) -> Result<bool, IdempotencyError> {
        let first = self.take(state, nonce).await?;
        if first {
            self.taken(state, nonce, StatusCode::OK).await;
        }
        Ok(first)
    }
}
