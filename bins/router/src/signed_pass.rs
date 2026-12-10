//! An edge server's word for the visitor it passes a connection on for (decision 0167): its router signs each PROXY
//! header with its own key, in an extension of the header, so the router it reaches believes the visitor the header
//! names from that router alone, not from anything else that leaves the edge server from its address (an app on it).
//! The signature covers what the header says (both addresses and ports), when it was said, and the key of the router
//! it was said to, so it is good at that router alone, and for five minutes: servers' clocks are kept, as the grants
//! they check already need.

use weft_adapter_crypto::RouterKey;

use crate::hop::HopKey;
use crate::proxy_v2;

/// The extension's kind: the first PROXY v2 leaves to an application (`PP2_TYPE_MIN_CUSTOM`).
pub(crate) const KIND: u8 = 0xE0;

/// How the extension is laid out: this byte, the second it was said (8 bytes), and the signature (64 bytes).
const VERSION: u8 = 1;

/// How far from the receiving router's clock a signature's second may be.
const SAID_WITHIN_SECONDS: u64 = 300;

/// Why a header is not believed.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum NotSigned {
    /// It carries no signature at all.
    Missing,
    /// Its extension is not one this router reads.
    Unreadable,
    /// It was said too long ago, or too far ahead of this router's clock.
    Stale,
    /// The signature is not the sending router's over what the header says, said to this router.
    Forged,
}

/// `header` signed with `key` at `second`, for the router whose key is `to`.
pub(crate) fn sign(header: Vec<u8>, key: &HopKey, second: u64, to: &str) -> Vec<u8> {
    proxy_v2::with_extension(header, KIND, |said| {
        let signature = key.sign(&message(said, second, to));
        [[VERSION].as_slice(), &second.to_be_bytes(), &signature].concat()
    })
}

/// Whether `header` is signed by the router whose key is `from`, for the router whose key is `own`, within five
/// minutes of `now` (a second).
pub(crate) fn check(header: &[u8], from: &str, own: &str, now: u64) -> Result<(), NotSigned> {
    let value = proxy_v2::extension(header, KIND).ok_or(NotSigned::Missing)?;
    let [version, rest @ ..] = value else { return Err(NotSigned::Unreadable) };
    let (Some(second), Some(signature)) = (rest.get(..8), rest.get(8..)) else {
        return Err(NotSigned::Unreadable);
    };
    let second = u64::from_be_bytes(second.try_into().map_err(|_| NotSigned::Unreadable)?);
    if *version != VERSION || signature.len() != 64 {
        return Err(NotSigned::Unreadable);
    }
    if second.abs_diff(now) > SAID_WITHIN_SECONDS {
        return Err(NotSigned::Stale);
    }
    let said = proxy_v2::said(header).ok_or(NotSigned::Unreadable)?;
    match RouterKey::signed(from, &message(&said, second, own), signature) {
        true => Ok(()),
        false => Err(NotSigned::Forged),
    }
}

/// What is signed: the purpose, what the header says, the second, and the receiving router's key.
fn message(said: &[u8], second: u64, to: &str) -> Vec<u8> {
    [b"weft edge pass v1\0".as_slice(), said, &second.to_be_bytes(), to.as_bytes()].concat()
}

#[cfg(test)]
#[path = "signed_pass_tests.rs"]
mod tests;
