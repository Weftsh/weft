//! The JWTs a server signs for its apps with its identity key (decisions 0059, 0167): EdDSA, the key's id in `kid`,
//! each part in base64url. What they claim is each header's own (`VisitorClaims`, `CallerClaims`).

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use weft_domain::base64url;

#[derive(Serialize, Deserialize)]
struct JwtHeader {
    alg: String,
    kid: String,
    typ: String,
}

/// The JWT: `<header>.<claims>.<signature>`, each in base64url, signed by `sign` over the first two and the dot
/// between them, under the key `kid` names.
pub(crate) fn encode<T: Serialize>(claims: &T, kid: &str, sign: impl FnOnce(&[u8]) -> Vec<u8>) -> String {
    let header = JwtHeader { alg: "EdDSA".to_owned(), kid: kid.to_owned(), typ: "JWT".to_owned() };
    let header = base64url::encode(&serde_json::to_vec(&header).unwrap_or_default());
    let claims = base64url::encode(&serde_json::to_vec(claims).unwrap_or_default());
    let signed = format!("{header}.{claims}");
    let signature = base64url::encode(&sign(signed.as_bytes()));
    format!("{signed}.{signature}")
}

/// The `kid` and claims of a JWT whose header says EdDSA and whose signature `verify` accepts over its first two
/// parts. It does not judge `exp` or `aud`: whoever reads it does, at their own time and host.
pub(crate) fn decode<T: DeserializeOwned>(
    token: &str,
    verify: impl FnOnce(&[u8], &[u8]) -> bool,
) -> Option<(String, T)> {
    let mut parts = token.split('.');
    let (header, claims, signature) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let header: JwtHeader = serde_json::from_slice(&base64url::decode(header)?).ok()?;
    let signed = token.get(..token.len().saturating_sub(signature.len() + 1))?;
    if header.alg != "EdDSA" || !verify(signed.as_bytes(), &base64url::decode(signature)?) {
        return None;
    }
    Some((header.kid, serde_json::from_slice(&base64url::decode(claims)?).ok()?))
}
