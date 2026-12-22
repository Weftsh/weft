//! SHA-256 of a file's bytes, as `sha256sum` prints it: how a release's archive is checked against the
//! `SHA256SUMS` its signature covers (decision 0069); and of a page's own inline scripts and styles, which its
//! Content-Security-Policy names (decision 0120); and of a PKCE verifier, the challenge an MCP client's code carries
//! (decision 0161); and of what a server keeps in its team's bucket, which the control plane seals
//! (decision 0227).

use sha2::{Digest, Sha256};

/// The SHA-256 of `bytes`, in lowercase hexadecimal.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    crate::ed25519::hex(&Sha256::digest(bytes))
}

/// The SHA-256 of all `from` holds, in lowercase hexadecimal, and how many bytes that is: a file of any size, read a
/// piece at a time.
pub fn sha256_of(mut from: impl std::io::Read) -> std::io::Result<(String, u64)> {
    let (mut digest, mut bytes) = (Sha256::new(), 0_u64);
    let mut piece = vec![0; 1 << 16];
    loop {
        let read = match from.read(&mut piece) {
            Ok(0) => return Ok((crate::ed25519::hex(&digest.finalize()), bytes)),
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        digest.update(piece.get(..read).unwrap_or_default());
        bytes = bytes.saturating_add(read as u64);
    }
}

/// `sha256-…`, how a Content-Security-Policy names the inline script or style `text` (in single quotes).
#[must_use]
pub fn csp_hash(text: &str) -> String {
    format!("sha256-{}", crate::ssh::base64(&Sha256::digest(text.as_bytes())))
}

/// The S256 challenge of a PKCE `verifier` (RFC 7636): its SHA-256, in base64url with no padding.
#[must_use]
pub fn pkce_challenge(verifier: &str) -> String {
    weft_domain::base64url::encode(&Sha256::digest(verifier.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prints_the_digest_as_sha256sum_does() {
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        let large = vec![7; 100_000];
        assert_eq!(sha256_of(large.as_slice()).unwrap(), (sha256_hex(&large), 100_000));
    }

    #[test]
    fn names_an_inline_script_as_a_browser_hashes_it() {
        // As `printf %s 'alert(1)' | openssl dgst -sha256 -binary | base64` prints it.
        assert_eq!(csp_hash("alert(1)"), "sha256-bhHHL3z2vDgxUt0W3dWQOrprscmda2Y5pLsLg4GF+pI=");
        assert_eq!(csp_hash(""), "sha256-47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=");
    }

    #[test]
    fn makes_a_pkce_challenge_as_s256_does() {
        // As Python's `base64.urlsafe_b64encode(hashlib.sha256(v).digest()).rstrip(b"=")` prints it.
        let verifier = "a-verifier-of-forty-three-characters-0123456";
        assert_eq!(pkce_challenge(verifier), "LSfGx-vGuxibVzLnGd6UH91seZXpJFuk4lLx0rHl4R8");
        assert_ne!(pkce_challenge("another"), pkce_challenge(verifier));
    }
}
