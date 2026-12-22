//! What a server asks the control plane to seal before it keeps it in the team's bucket (decision 0227): one
//! object, by its key, and the size and digest of what it holds. The seal is the control plane's signature over those
//! (`weft_domain::KeptObject::sealed`), kept at the end of the object itself, so the two are never apart, and checked
//! by whichever server reads it back against the keys `GET /v1/agent/storage` names.

use serde::{Deserialize, Serialize};
use weft_domain::{Contents, KeptObject};

use crate::bounded::{Name, Text};
use crate::operations::Method;
use crate::preview::{hex, unhex};

/// Where a server asks for a seal.
pub const SEAL_ROUTE: (Method, &str) = (Method::Post, "/v1/agent/seals");

/// An object a server is about to keep in its team's bucket.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SealRequest {
    pub server: Name,
    /// The job that made it, where one did: what a server that builds for another keeps it by, since nothing of the
    /// app is placed there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<Name>,
    /// Its key: `images/<project>/<revision>.tar.gz`, say.
    pub object: Text<300>,
    pub sha256: Name,
    pub bytes: u64,
}

/// The control plane's signature over an object's key, digest and size.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seal {
    seal: String,
}

/// How long a seal is at the end of an object: a line of its own, always the same length.
pub const TRAILER: usize = BEFORE.len() + SIGNATURE + AFTER.len();
const BEFORE: &str = "\nweft-seal v1 ";
const AFTER: &str = "\n";
/// An Ed25519 signature in hexadecimal.
const SIGNATURE: usize = 128;

impl Seal {
    /// `object`'s, holding `contents`, signed with `sign`.
    pub fn of(object: &KeptObject, contents: &Contents, sign: impl FnOnce(&[u8]) -> Vec<u8>) -> Self {
        Self { seal: hex(&sign(&object.sealed(contents))) }
    }

    /// Whether it seals `object` as holding `contents`: `verify` accepts it over exactly that.
    pub fn seals(
        &self,
        object: &KeptObject,
        contents: &Contents,
        verify: impl FnOnce(&[u8], &[u8]) -> bool,
    ) -> bool {
        unhex(&self.seal).is_some_and(|signature| verify(&object.sealed(contents), &signature))
    }

    /// The line it is at the end of the object it seals. None where it is not a signature as long as one is.
    pub fn trailer(&self) -> Option<String> {
        let line = format!("{BEFORE}{}{AFTER}", self.seal);
        (line.len() == TRAILER && Self::read(line.as_bytes()).is_some()).then_some(line)
    }

    /// The seal in an object's last `TRAILER` bytes; none where they are something else.
    pub fn read(trailer: &[u8]) -> Option<Self> {
        let seal = std::str::from_utf8(trailer).ok()?.strip_prefix(BEFORE)?.strip_suffix(AFTER)?;
        let digits = seal.len() == SIGNATURE && seal.bytes().all(|digit| digit.is_ascii_hexdigit());
        digits.then(|| Self { seal: seal.to_owned() })
    }
}

#[cfg(test)]
mod tests {
    use weft_domain::{ProjectId, RevisionId};

    use super::*;

    fn build(revision: &str) -> KeptObject {
        KeptObject::Build {
            project: ProjectId::parse("prj_1").unwrap(),
            revision: RevisionId::parse(revision).unwrap(),
        }
    }

    /// A stand-in for a signature: the message's own bytes added up, 64 of them.
    fn sign(message: &[u8]) -> Vec<u8> {
        let sum = message.iter().fold(7u8, |sum, byte| sum.wrapping_mul(31).wrapping_add(*byte));
        vec![sum; 64]
    }

    #[test]
    fn a_seal_is_read_back_from_the_end_of_what_it_seals_and_holds_for_that_alone() {
        let contents = Contents::new(&"a".repeat(64), 5).unwrap();
        let seal = Seal::of(&build("rev_1"), &contents, sign);
        let trailer = seal.trailer().unwrap();
        assert_eq!(trailer.len(), TRAILER);
        let read = Seal::read(trailer.as_bytes()).unwrap();
        assert_eq!(read, seal);
        let verify = |message: &[u8], signature: &[u8]| sign(message) == signature;
        assert!(read.seals(&build("rev_1"), &contents, verify));
        assert!(!read.seals(&build("rev_2"), &contents, verify));
        assert!(!read.seals(&build("rev_1"), &Contents::new(&"a".repeat(64), 6).unwrap(), verify));
    }

    #[test]
    fn what_is_not_a_seal_is_none() {
        let line = Seal { seal: "ab".repeat(64) }.trailer().unwrap();
        assert!(Seal::read(line.as_bytes()).is_some());
        for bad in [&line[1..], &line.replace("v1", "v2"), &line.replace("ab", "zz"), "", "\u{e9}"] {
            assert_eq!(Seal::read(bad.as_bytes()), None, "{bad}");
        }
        assert_eq!(Seal { seal: "abcd".to_owned() }.trailer(), None, "too short to be a signature");
        assert_eq!(Seal { seal: "é".repeat(64) }.trailer(), None);
    }
}
