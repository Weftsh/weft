//! Signatures the control plane makes and routers check: grants that open previews (decision 0014). A
//! router holds only the public key, so it can check a grant but never make one.

/// Signs with the control plane's private key.
///
/// - `public_key` is printable, and is all a `SignatureCheck` needs to check what `sign` made.
pub trait Signer: Send + Sync {
    fn sign(&self, message: &[u8]) -> Vec<u8>;

    fn public_key(&self) -> String;
}

/// Checks a signature against a public key.
///
/// - True only for a signature its signer made over exactly this message: a changed message, another
///   signer's signature or a malformed key or signature is false, never an error or a panic.
pub trait SignatureCheck: Send + Sync {
    fn verify(&self, public_key: &str, message: &[u8], signature: &[u8]) -> bool;
}
