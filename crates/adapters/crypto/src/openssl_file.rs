//! OpenSSL-compatible `Salted__` AES-256-CBC files (PBKDF2-HMAC-SHA256).
//!
//! Decrypt with:
//! `openssl enc -d -aes-256-cbc -pbkdf2 -iter 600000 -in FILE -out OUT -pass pass:KEY`

use aes::Aes256;
use aes::cipher::{BlockModeDecrypt, BlockModeEncrypt, KeyIvInit};
use base64::Engine;
use chacha20poly1305::aead::rand_core::{OsRng, RngCore};
use pbkdf2::pbkdf2_hmac;
use sha2::Sha256;

use crate::ed25519;

/// PBKDF2 iterations: matches modern OpenSSL defaults for `enc -pbkdf2`.
pub const PBKDF2_ITERS: u32 = 600_000;

const MAGIC: &[u8] = b"Salted__";
const SALT_LEN: usize = 8;
const KEY_LEN: usize = 32;
const IV_LEN: usize = 16;

type Aes256CbcEnc = cbc::Encryptor<Aes256>;
type Aes256CbcDec = cbc::Decryptor<Aes256>;

/// 32 random bytes, hex-encoded (64 chars). Never store or log this.
#[must_use]
pub fn one_time_passphrase() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    ed25519::hex(&bytes)
}

/// Encrypt `plaintext` into OpenSSL `Salted__` wire bytes using `passphrase`.
pub fn encrypt_aes256_cbc_pbkdf2(plaintext: &[u8], passphrase: &str) -> Result<Vec<u8>, String> {
    let mut salt = [0u8; SALT_LEN];
    OsRng.fill_bytes(&mut salt);
    let (key, iv) = derive_key_iv(passphrase.as_bytes(), &salt);
    let ciphertext =
        Aes256CbcEnc::new((&key).into(), (&iv).into()).encrypt_padded_vec::<block_padding::Pkcs7>(plaintext);
    let mut out = Vec::with_capacity(MAGIC.len() + SALT_LEN + ciphertext.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// Decrypt OpenSSL `Salted__` wire bytes with `passphrase`. The format proves nothing about who made it: a wrong
/// passphrase is refused only where the padding it finds is not one, and 1 in 256 finds one and answers with noise.
pub fn decrypt_aes256_cbc_pbkdf2(blob: &[u8], passphrase: &str) -> Result<Vec<u8>, String> {
    let header_len = MAGIC.len() + SALT_LEN;
    if blob.len() < header_len + 16 {
        return Err("encrypted file too short".into());
    }
    let magic = blob.get(..MAGIC.len()).ok_or_else(|| "encrypted file too short".to_owned())?;
    if magic != MAGIC {
        return Err("not an OpenSSL Salted__ file".into());
    }
    let salt = blob.get(MAGIC.len()..header_len).ok_or_else(|| "encrypted file too short".to_owned())?;
    let ciphertext = blob.get(header_len..).ok_or_else(|| "encrypted file too short".to_owned())?;
    let (key, iv) = derive_key_iv(passphrase.as_bytes(), salt);
    Aes256CbcDec::new((&key).into(), (&iv).into())
        .decrypt_padded_vec::<block_padding::Pkcs7>(ciphertext)
        .map_err(|_| "decryption failed (bad key or corrupt file)".into())
}

/// Base64 of the Salted__ blob, for a plain-text email body (no MIME attachment).
#[must_use]
pub fn encode_blob_base64(blob: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(blob)
}

/// Decode a base64 Salted__ blob from an email body.
pub fn decode_blob_base64(b64: &str) -> Result<Vec<u8>, String> {
    base64::engine::general_purpose::STANDARD
        .decode(b64.trim().as_bytes())
        .map_err(|e| format!("invalid base64: {e}"))
}

/// Copy-pasteable OpenSSL decrypt one-liner for the UI (shown once).
#[must_use]
pub fn decrypt_command(filename: &str, passphrase: &str) -> String {
    format!(
        "openssl enc -d -aes-256-cbc -pbkdf2 -iter {PBKDF2_ITERS} -in {filename} -out .env -pass pass:{passphrase}"
    )
}

fn derive_key_iv(passphrase: &[u8], salt: &[u8]) -> ([u8; KEY_LEN], [u8; IV_LEN]) {
    let mut derived = [0u8; KEY_LEN + IV_LEN];
    pbkdf2_hmac::<Sha256>(passphrase, salt, PBKDF2_ITERS, &mut derived);
    let mut key = [0u8; KEY_LEN];
    let mut iv = [0u8; IV_LEN];
    // `derived` is exactly KEY_LEN + IV_LEN bytes; split_at cannot fail on that length.
    let (key_bytes, iv_bytes) = derived.split_at(KEY_LEN);
    key.copy_from_slice(key_bytes);
    iv.copy_from_slice(iv_bytes);
    (key, iv)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::process::Command;

    #[test]
    fn round_trips_in_rust() {
        let pass = one_time_passphrase();
        let plain = b"API_KEY=secret\nOTHER=value with spaces\n";
        let blob = encrypt_aes256_cbc_pbkdf2(plain, &pass).expect("encrypt");
        assert!(blob.starts_with(MAGIC));
        let back = decrypt_aes256_cbc_pbkdf2(&blob, &pass).expect("decrypt");
        assert_eq!(back, plain);
    }

    /// `x=1` as `openssl enc -e -pbkdf2 -iter 600000 -S 0102030405060708 -pass pass:right` writes it, its salt before it.
    const KEPT: &str = "U2FsdGVkX18BAgMEBQYHCPReKogUx+2zqO5skw4F/zw=";

    /// Of one blob, so that it says the same each time: with a salt of its own each run, 1 run in 256 found padding.
    #[test]
    fn wrong_passphrase_fails() {
        let blob = decode_blob_base64(KEPT).expect("base64");
        assert_eq!(decrypt_aes256_cbc_pbkdf2(&blob, "right").expect("decrypt"), b"x=1\n");
        assert!(decrypt_aes256_cbc_pbkdf2(&blob, "wrong").is_err());
        // One that finds padding by chance answers, and never with what was sealed.
        let noise = decrypt_aes256_cbc_pbkdf2(&blob, "wrong-70").expect("padding by chance");
        assert!(!noise.windows(3).any(|three| three == b"x=1"), "{noise:?}");
    }

    #[test]
    fn openssl_cli_decrypts_our_blob() {
        let openssl = which_openssl();
        let pass = one_time_passphrase();
        let plain = "DATABASE_URL=postgres://u:p@h/db\nTOKEN=abc-123\n";
        let blob = encrypt_aes256_cbc_pbkdf2(plain.as_bytes(), &pass).expect("encrypt");
        let dir = weft_testkit::TempDir::new("openssl-file");
        let enc = dir.path().join("vars.env.enc");
        let out = dir.path().join(".env");
        std::fs::write(&enc, &blob).expect("write enc");
        let status = Command::new(&openssl)
            .args([
                "enc",
                "-d",
                "-aes-256-cbc",
                "-pbkdf2",
                "-iter",
                &PBKDF2_ITERS.to_string(),
                "-in",
                enc.to_str().expect("utf8"),
                "-out",
                out.to_str().expect("utf8"),
                "-pass",
                &format!("pass:{pass}"),
            ])
            .status()
            .expect("run openssl");
        assert!(status.success(), "openssl decrypt failed");
        let got = std::fs::read_to_string(&out).expect("read out");
        assert_eq!(got, plain);
    }

    #[test]
    fn we_decrypt_openssl_cli_blob() {
        let openssl = which_openssl();
        let pass = one_time_passphrase();
        let plain = "FROM_OPENSSL=yes\n";
        let dir = weft_testkit::TempDir::new("openssl-file-cli");
        let plain_path = dir.path().join("plain.env");
        let enc = dir.path().join("out.env.enc");
        {
            let mut f = std::fs::File::create(&plain_path).expect("plain");
            f.write_all(plain.as_bytes()).expect("write");
        }
        let status = Command::new(&openssl)
            .args([
                "enc",
                "-e",
                "-aes-256-cbc",
                "-pbkdf2",
                "-iter",
                &PBKDF2_ITERS.to_string(),
                "-salt",
                "-in",
                plain_path.to_str().expect("utf8"),
                "-out",
                enc.to_str().expect("utf8"),
                "-pass",
                &format!("pass:{pass}"),
            ])
            .status()
            .expect("run openssl");
        assert!(status.success(), "openssl encrypt failed");
        let blob = std::fs::read(&enc).expect("read enc");
        let back = decrypt_aes256_cbc_pbkdf2(&blob, &pass).expect("decrypt openssl blob");
        assert_eq!(String::from_utf8(back).expect("utf8"), plain);
    }

    #[test]
    fn decrypt_command_names_iters_and_file() {
        let cmd = decrypt_command("shop-production.env.enc", "deadbeef");
        assert!(cmd.contains("600000"));
        assert!(cmd.contains("shop-production.env.enc"));
        assert!(cmd.contains("pass:deadbeef"));
    }

    fn which_openssl() -> String {
        for candidate in ["openssl", "/usr/bin/openssl", "/bin/openssl"] {
            if Command::new(candidate).arg("version").output().map(|o| o.status.success()).unwrap_or(false) {
                return candidate.to_string();
            }
        }
        panic!("openssl CLI not found; install openssl for this test");
    }
}
