//! Passwords kept as Argon2id digests, written as every Argon2 tool writes them
//! (`$argon2id$v=19$m=19456,t=2,p=1$salt$hash`).

use argon2::password_hash::Error;
use argon2::password_hash::phc::PasswordHash;
use argon2::{Argon2, Params, PasswordHasher, PasswordVerifier};
use weft_ports::{NoDigest, NotADigest, PasswordDigest, Passwords};

/// Argon2 version 1.3, the newest, which a digest writes as `v=19`.
const VERSION: u32 = 19;
/// The most one check may take, in KiB and in passes: a digest says itself what checking it costs, and each guess at the
/// password costs that again.
const MOST_MEMORY: u32 = 64 * 1024;
const MOST_PASSES: u32 = 16;

/// Makes digests with the crate's own parameters, 19 MiB and 2 passes, which are OWASP's for Argon2id.
#[derive(Debug, Clone, Copy, Default)]
pub struct Argon2id;

impl Passwords for Argon2id {
    fn digest(&self, password: &str) -> Result<PasswordDigest, NoDigest> {
        let made: PasswordHash =
            Argon2::default().hash_password(password.as_bytes()).map_err(|_| NoDigest)?;
        Ok(PasswordDigest::read_by_its_adapter(made.to_string()))
    }

    fn read(&self, text: &str) -> Result<PasswordDigest, NotADigest> {
        let hash = PasswordHash::new(text).map_err(|_| NotADigest)?;
        let params = Params::try_from(&hash).map_err(|_| NotADigest)?;
        let whole = hash.salt.is_some() && hash.hash.is_some();
        let ours = hash.algorithm.as_str() == "argon2id" && hash.version == Some(VERSION);
        if !(whole && ours && params.m_cost() <= MOST_MEMORY && params.t_cost() <= MOST_PASSES) {
            return Err(NotADigest);
        }
        // What Argon2 itself would refuse at each check, such as a salt that is too short, it refuses here.
        match Argon2::default().verify_password(b"", &hash) {
            Ok(()) | Err(Error::PasswordInvalid) => Ok(PasswordDigest::read_by_its_adapter(text.to_owned())),
            Err(_) => Err(NotADigest),
        }
    }

    fn is(&self, password: &str, digest: &PasswordDigest) -> bool {
        // By the digest's own parameters; the two hashes are compared in constant time.
        PasswordHash::new(digest.as_str())
            .is_ok_and(|hash| Argon2::default().verify_password(password.as_bytes(), &hash).is_ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::passwords_contract!(Argon2id);

    /// Of `password` and the salt `somesalt`, from the tests of Argon2's own reference program.
    const OF_THE_REFERENCE: &str =
        "$argon2id$v=19$m=65536,t=2,p=1$c29tZXNhbHQ$CTFhFdXPJO1aFaMaO6Mm5c8y7cJHAph8ArZWb2GRPPc";

    #[test]
    fn checks_a_digest_another_argon2_tool_wrote() {
        let digest = Argon2id.read(OF_THE_REFERENCE).unwrap();
        assert!(Argon2id.is("password", &digest));
        assert!(!Argon2id.is("Password", &digest));
    }

    #[test]
    fn makes_digests_as_owasp_asks() {
        let made = Argon2id.digest("a password of its own").unwrap();
        assert!(made.as_str().starts_with("$argon2id$v=19$m=19456,t=2,p=1$"), "{}", made.as_str());
    }

    #[test]
    fn refuses_what_is_no_argon2id_digest_or_would_cost_too_much_to_check() {
        // Each below is this one but for what it is refused for.
        assert!(Argon2id.read(OF_THE_REFERENCE).is_ok());
        let but = |from: &str, to: &str| {
            assert!(OF_THE_REFERENCE.contains(from), "{from}");
            OF_THE_REFERENCE.replacen(from, to, 1)
        };
        for (why, text) in [
            ("Argon2i", but("argon2id", "argon2i")),
            ("Argon2d", but("argon2id", "argon2d")),
            ("bcrypt", "$2b$12$R9h/cIPz0gi.URNNX3kh2OPST9/PgBkqquzi.Ss7KIUgO2t0jWMUW".to_owned()),
            ("an older version", but("v=19", "v=16")),
            ("no version", but("$v=19", "")),
            ("no salt and no hash", "$argon2id$v=19$m=65536,t=2,p=1".to_owned()),
            ("no hash", but("$CTFhFdXPJO1aFaMaO6Mm5c8y7cJHAph8ArZWb2GRPPc", "")),
            ("a salt that is too short", but("c29tZXNhbHQ", "c29tZQ")),
            ("too little memory for its lanes", but("m=65536,t=2,p=1", "m=8,t=2,p=4")),
            ("more memory than a check may take", but("m=65536", "m=65537")),
            ("more passes than a check may take", but("t=2", "t=17")),
            ("what a shell leaves of it, unquoted", "=19=65536,t=2,p=1".to_owned()),
            ("a quote around it", format!("'{OF_THE_REFERENCE}'")),
        ] {
            assert_eq!(Argon2id.read(&text), Err(NotADigest), "{why}: {text}");
        }
    }
}
