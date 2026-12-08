//! SHA-256 of a file's bytes, as `sha256sum` prints it: how a release's archive is checked against the
//! `SHA256SUMS` its signature covers (decision 0069); and of a page's own inline scripts and styles, which its
//! Content-Security-Policy names (decision 0120).

use sha2::{Digest, Sha256};

/// The SHA-256 of `bytes`, in lowercase hexadecimal.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    crate::ed25519::hex(&Sha256::digest(bytes))
}

/// `sha256-…`, how a Content-Security-Policy names the inline script or style `text` (in single quotes).
#[must_use]
pub fn csp_hash(text: &str) -> String {
    format!("sha256-{}", crate::ssh::base64(&Sha256::digest(text.as_bytes())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prints_the_digest_as_sha256sum_does() {
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    }

    #[test]
    fn names_an_inline_script_as_a_browser_hashes_it() {
        // As `printf %s 'alert(1)' | openssl dgst -sha256 -binary | base64` prints it.
        assert_eq!(csp_hash("alert(1)"), "sha256-bhHHL3z2vDgxUt0W3dWQOrprscmda2Y5pLsLg4GF+pI=");
        assert_eq!(csp_hash(""), "sha256-47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=");
    }
}
