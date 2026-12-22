//! The server's own identity key (decision 0059): 32 random bytes made once in its data directory, by whichever of
//! the agent and the router needs it first, readable by its owner alone and never replaced. The router signs who
//! opened an app with it; the agent gives every app process its public half as a JWK.

use std::io::{ErrorKind, Write as _};
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::Path;

use chacha20poly1305::aead::OsRng;
use chacha20poly1305::aead::rand_core::RngCore;
use sha2::{Digest, Sha256};
use weft_domain::base64url;
use weft_ports::Signer;

use crate::SecretKey;
use crate::ed25519::{Ed25519Signer, hex};

/// What the key is derived for, so its bytes sign nothing else.
const PURPOSE: &[u8] = b"weft visitor identity v1";

pub struct IdentityKey {
    signer: Ed25519Signer,
    kid: String,
}

impl std::fmt::Debug for IdentityKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IdentityKey").field("kid", &self.kid).finish_non_exhaustive()
    }
}

impl IdentityKey {
    /// The key kept at `path`, made there first if there is none. Two processes that both find none keep the
    /// same one: each writes its own beside it and links it into place, and whoever comes second reads the first.
    pub fn kept_at(path: &Path) -> std::io::Result<Self> {
        let signer = kept_signer(path, PURPOSE)?;
        let digest = Sha256::digest(signer.public_bytes());
        let kid = hex(digest.get(..8).unwrap_or_default());
        Ok(Self { signer, kid })
    }

    /// Which key this is, as a JWT's header and the JWK name it: 16 hexadecimal digits of its SHA-256.
    #[must_use]
    pub fn kid(&self) -> &str {
        &self.kid
    }

    /// The public half, as the JWK an app is given.
    #[must_use]
    pub fn jwk(&self) -> String {
        let x = base64url::encode(&self.signer.public_bytes());
        format!(r#"{{"crv":"Ed25519","kid":"{}","kty":"OKP","x":"{x}"}}"#, self.kid)
    }
}

impl Signer for IdentityKey {
    fn sign(&self, message: &[u8]) -> Vec<u8> {
        self.signer.sign(message)
    }

    fn public_key(&self) -> String {
        self.signer.public_key()
    }
}

/// The signer for `purpose` from the secret kept at `path`, made there first if there is none.
pub(crate) fn kept_signer(path: &Path, purpose: &[u8]) -> std::io::Result<Ed25519Signer> {
    let secret = match std::fs::read_to_string(path) {
        Ok(secret) => secret,
        Err(error) if error.kind() == ErrorKind::NotFound => make(path)?,
        Err(error) => return Err(error),
    };
    let secret = SecretKey::parse(&secret).map_err(|_| {
        std::io::Error::new(ErrorKind::InvalidData, format!("{} does not hold a key", path.display()))
    })?;
    Ok(Ed25519Signer::derived_for(&secret, purpose))
}

fn random_hex(bytes: usize) -> String {
    let mut random = vec![0u8; bytes];
    OsRng.fill_bytes(&mut random);
    hex(&random)
}

/// Writes a new secret beside `path`, its owner's alone, and links it into place unless one got there first:
/// the secret at `path` afterwards.
fn make(path: &Path) -> std::io::Result<String> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(dir)?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("identity-key");
    let temp = dir.join(format!(".{name}.{}.tmp", random_hex(8)));
    let secret = random_hex(32);
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)
        .and_then(|mut file| file.write_all(secret.as_bytes()).and_then(|()| file.sync_all()));
    let linked = written.and_then(|()| std::fs::hard_link(&temp, path));
    let _gone = std::fs::remove_file(&temp);
    match linked {
        Ok(()) => Ok(secret),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => std::fs::read_to_string(path),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    use weft_ports::SignatureCheck as _;

    use super::*;
    use crate::Ed25519Check;

    #[test]
    fn is_made_once_for_its_owner_alone_and_kept() {
        let dir = weft_testkit::TempDir::new("identity-key");
        let path = dir.path().join("data").join("identity-key");
        let first = IdentityKey::kept_at(&path).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "nobody but its owner reads it");
        let again = IdentityKey::kept_at(&path).unwrap();
        assert_eq!((first.kid(), first.public_key()), (again.kid(), again.public_key()));
        assert_eq!(first.kid().len(), 16);
        let left: Vec<_> = std::fs::read_dir(path.parent().unwrap()).unwrap().collect();
        assert_eq!(left.len(), 1, "nothing is left beside it");
    }

    #[test]
    fn two_processes_making_it_at_once_keep_the_same_key() {
        let dir = weft_testkit::TempDir::new("identity-race");
        let path = dir.path().join("identity-key");
        let makers: Vec<_> = (0..8)
            .map(|_| {
                let path = path.clone();
                std::thread::spawn(move || IdentityKey::kept_at(&path).unwrap().public_key())
            })
            .collect();
        let keys: std::collections::BTreeSet<String> =
            makers.into_iter().map(|m| m.join().unwrap()).collect();
        assert_eq!(keys.len(), 1, "{keys:?}");
    }

    #[test]
    fn signs_what_its_jwk_checks() {
        let dir = weft_testkit::TempDir::new("identity-jwk");
        let key = IdentityKey::kept_at(&dir.path().join("identity-key")).unwrap();
        let jwk: std::collections::BTreeMap<String, String> = parse(&key.jwk());
        assert_eq!(
            (jwk["kty"].as_str(), jwk["crv"].as_str(), jwk["kid"].as_str()),
            ("OKP", "Ed25519", key.kid())
        );
        let public = format!("ed25519:{}", hex(&base64url::decode(&jwk["x"]).unwrap()));
        let signature = key.sign(b"header.claims");
        assert!(Ed25519Check.verify(&public, b"header.claims", &signature));
        assert!(!Ed25519Check.verify(&public, b"header.other", &signature));
    }

    #[test]
    fn is_not_the_control_planes_grant_key_from_the_same_bytes() {
        let dir = weft_testkit::TempDir::new("identity-purpose");
        let path = dir.path().join("identity-key");
        let key = IdentityKey::kept_at(&path).unwrap();
        let secret = SecretKey::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_ne!(key.public_key(), Ed25519Signer::derived_from(&secret).public_key());
    }

    #[test]
    fn refuses_a_file_that_holds_no_key() {
        let dir = weft_testkit::TempDir::new("identity-bad");
        let path = dir.path().join("identity-key");
        std::fs::write(&path, "not a key").unwrap();
        let error = IdentityKey::kept_at(&path).unwrap_err();
        assert!(error.to_string().contains("does not hold a key"), "{error}");
    }

    /// A flat JSON object of strings, as `jwk` writes it.
    fn parse(json: &str) -> std::collections::BTreeMap<String, String> {
        json.trim_matches(['{', '}'])
            .split(',')
            .map(|pair| {
                let (name, value) = pair.split_once(':').unwrap();
                (name.trim_matches('"').to_owned(), value.trim_matches('"').to_owned())
            })
            .collect()
    }
}
