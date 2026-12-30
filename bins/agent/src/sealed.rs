//! What a server takes back from the team's bucket to run, or to build from (decision 0227): only what the
//! control plane sealed. Every server of the team holds the bucket's key, and may hold it still once it is removed, so
//! what the bucket holds says nothing of who put it there. Before an object is kept here its digest is sealed by the
//! control plane, which seals for a server that runs or built that app alone, and the seal is kept at the object's
//! end. What is read back is digested again and checked against the control plane's keys, asked for each time, and only
//! then is there a `Checked` to unpack or bytes to read: an object with no seal, or another's, is left where it is.

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use weft_adapter_crypto::{Ed25519Check, sha256_hex, sha256_of};
use weft_contracts::seals::{Seal, TRAILER};
use weft_contracts::{ApiError, ErrorCode};
use weft_domain::ObjectKey;
use weft_domain::kept::{Contents, KeptObject};
use weft_ports::SignatureCheck;

use crate::shelf::{Held, Shelf};

/// Asks the control plane to seal an object holding `Contents`, made by the job named where one made it.
pub(crate) type Sealer =
    Arc<dyn Fn(&KeptObject, &Contents, Option<&str>) -> Result<Seal, ApiError> + Send + Sync>;

/// The team's bucket, and what tells what in it counts. What it holds is read through here alone, checked.
#[derive(Clone)]
pub(crate) struct TeamBucket {
    shelf: Arc<dyn Shelf>,
    keys: Vec<String>,
    sealer: Sealer,
    /// `LARGEST_ARCHIVE`, or less in a test.
    largest: u64,
}

/// What reading an object back found.
#[derive(Debug)]
pub(crate) enum Taken<T> {
    Nothing,
    /// Something this server must not use, and why.
    Unsealed(&'static str),
    Sealed(T),
}

/// Why an object was not kept.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Unkept {
    /// The control plane does not seal it for this server, and will not when asked again.
    Refused(String),
    /// No server could take it back, now or later: it is larger than what is read of one.
    Unfit(String),
    /// The bucket or the control plane could not be reached, or did not take it.
    Away(String),
}

impl std::fmt::Display for Unkept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Self::Refused(why) | Self::Unfit(why) | Self::Away(why)) = self;
        f.write_str(why)
    }
}

/// A file taken from the bucket whose seal holds, without the seal. Made here alone, and removed once it is dropped.
#[derive(Debug)]
pub(crate) struct Checked {
    path: PathBuf,
}

impl Checked {
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Checked {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// The most an object held whole may be: the list of an app's caches, 4,000 names of at most a kilobyte.
const LARGEST_LIST: u64 = 8 << 20;

/// The most an archive kept here may be, its seal included: as much as S3 takes in one request, which is how each is
/// sent, and all that is fetched of one (`take_file`). Its seal says whose it is only once all of it has been
/// digested, so its size is what bounds an object nobody sealed. A project's build cache is dropped at as much.
const LARGEST_ARCHIVE: u64 = 5 << 30;

const NO_SEAL: &str = "nothing says the control plane sealed it";
const NOT_ITS_SEAL: &str = "its seal is not the control plane's for what it holds";
const TOO_LARGE: &str = "it is larger than anything the control plane seals there";
const SEALS_NOTHING: &str = "this server's control plane is older than its agent and seals nothing yet";

impl TeamBucket {
    /// `keys` are the control plane's, the one it seals with first. None where it is older than sealing: what is kept
    /// carries no seal then, as an agent as old kept it, and nothing here is taken back.
    pub(crate) fn new(shelf: Arc<dyn Shelf>, keys: Vec<String>, sealer: Sealer) -> Self {
        Self { shelf, keys, sealer, largest: LARGEST_ARCHIVE }
    }

    /// The control plane's key a build kept now is sealed under, when it seals.
    pub(crate) fn key(&self) -> Option<&str> {
        self.keys.first().map(String::as_str)
    }

    /// The one key anything taken here is sealed under: none while the control plane's key changes, when it may be either.
    pub(crate) fn only_key(&self) -> Option<&str> {
        self.key().filter(|_| self.keys.len() == 1)
    }

    /// Whether the bucket can be asked about `object` now.
    pub(crate) fn answers(&self, object: &KeptObject) -> bool {
        self.shelf.list(object.key().as_str()).is_ok()
    }

    /// Tries every kind of call to the bucket once, for its watch to note.
    pub(crate) fn probe(&self, server: &str) {
        crate::bucket_watch::probe(&*self.shelf, server);
    }

    /// Puts at `key` one of the files a sealed list is about to name, by its size and SHA-256.
    pub(crate) fn put_listed(&self, key: &ObjectKey, bytes: Vec<u8>) -> Result<(), String> {
        self.shelf.put(key, bytes)
    }

    /// The file at `key`, which must be the one a sealed list names.
    pub(crate) fn take_listed(&self, key: &ObjectKey, size: u64, sha256: &str) -> Result<Vec<u8>, String> {
        match self.shelf.get(key, size)? {
            Held::Whole(bytes) if bytes.len() as u64 == size && sha256_hex(&bytes) == sha256 => Ok(bytes),
            Held::Whole(_) => Err(format!("{key} is not what its manifest says")),
            Held::Larger => Err(format!("{key} is larger than the {size} bytes its manifest gives")),
            Held::Nothing => Err(format!("{key} is no longer in the bucket")),
        }
    }

    pub(crate) fn delete(&self, key: &ObjectKey) -> Result<(), String> {
        self.shelf.delete(key)
    }

    /// Keeps the file at `from`, which `job` made, as `object`: sealed, the seal written at the file's end. One larger
    /// than would be taken back is not kept.
    pub(crate) fn keep_file(
        &self,
        object: &KeptObject,
        from: &Path,
        job: Option<&str>,
    ) -> Result<(), Unkept> {
        let away = |e: std::io::Error| Unkept::Away(e.to_string());
        let bytes = std::fs::metadata(from).map_err(away)?.len();
        if bytes.saturating_add(TRAILER as u64) > self.largest {
            let most = self.largest;
            return Err(Unkept::Unfit(format!(
                "it packs to {bytes} bytes, more than the {most} kept of one"
            )));
        }
        if !self.keys.is_empty() {
            let (sha256, bytes) = File::open(from).and_then(sha256_of).map_err(away)?;
            let seal = self.seal(object, &sha256, bytes, job)?;
            let mut file = OpenOptions::new().append(true).open(from).map_err(away)?;
            file.write_all(seal.as_bytes()).and_then(|()| file.sync_all()).map_err(away)?;
        }
        self.shelf.put_file(&object.key(), from).map_err(Unkept::Away)
    }

    /// Keeps `bytes` as `object`, sealed.
    pub(crate) fn keep_bytes(&self, object: &KeptObject, mut bytes: Vec<u8>) -> Result<(), Unkept> {
        if !self.keys.is_empty() {
            let seal = self.seal(object, &sha256_hex(&bytes), bytes.len() as u64, None)?;
            bytes.extend_from_slice(seal.as_bytes());
        }
        self.shelf.put(&object.key(), bytes).map_err(Unkept::Away)
    }

    /// Fetches `object` to a new file at `to`, for nothing but its seal to hold for.
    pub(crate) fn take_file(&self, object: &KeptObject, to: PathBuf) -> Result<Taken<Checked>, String> {
        if self.keys.is_empty() {
            return self.left(object);
        }
        // From here on the file goes with it, whatever becomes of it.
        let fetched = Checked { path: to };
        match self.shelf.get_file(&object.key(), fetched.path(), self.largest)? {
            Held::Whole(()) => {}
            Held::Larger => return Ok(Taken::Unsealed(TOO_LARGE)),
            Held::Nothing => return Ok(Taken::Nothing),
        }
        let sealed = self.open(object, fetched.path()).map_err(|e| e.to_string())?;
        Ok(match sealed {
            Ok(()) => Taken::Sealed(fetched),
            Err(why) => Taken::Unsealed(why),
        })
    }

    /// The bytes kept as `object`, without their seal. More of them than a list may be are none the control plane sealed.
    pub(crate) fn take_bytes(&self, object: &KeptObject) -> Result<Taken<Vec<u8>>, String> {
        if self.keys.is_empty() {
            return self.left(object);
        }
        let mut bytes = match self.shelf.get(&object.key(), LARGEST_LIST)? {
            Held::Whole(bytes) => bytes,
            Held::Larger => return Ok(Taken::Unsealed(TOO_LARGE)),
            Held::Nothing => return Ok(Taken::Nothing),
        };
        let Some(length) = bytes.len().checked_sub(TRAILER) else { return Ok(Taken::Unsealed(NO_SEAL)) };
        let trailer = bytes.split_off(length);
        let checked = self.checked(object, &trailer, &sha256_hex(&bytes), bytes.len() as u64);
        Ok(match checked {
            Ok(()) => Taken::Sealed(bytes),
            Err(why) => Taken::Unsealed(why),
        })
    }

    /// What is made of `object` with no key to check it with: left there, if it is there at all.
    fn left<T>(&self, object: &KeptObject) -> Result<Taken<T>, String> {
        let there = self.shelf.list(object.key().as_str())?.contains(&object.key());
        Ok(if there { Taken::Unsealed(SEALS_NOTHING) } else { Taken::Nothing })
    }

    /// Checks the seal at the end of the file at `path`, and takes it off.
    fn open(&self, object: &KeptObject, path: &Path) -> std::io::Result<Result<(), &'static str>> {
        let mut file = OpenOptions::new().read(true).write(true).open(path)?;
        let Some(length) = file.metadata()?.len().checked_sub(TRAILER as u64) else {
            return Ok(Err(NO_SEAL));
        };
        file.seek(SeekFrom::Start(length))?;
        let mut trailer = Vec::with_capacity(TRAILER);
        (&mut file).take(TRAILER as u64).read_to_end(&mut trailer)?;
        // Not digested when it says itself that it is not sealed.
        if Seal::read(&trailer).is_none() {
            return Ok(Err(NO_SEAL));
        }
        file.rewind()?;
        let (sha256, bytes) = sha256_of((&mut file).take(length))?;
        let checked = self.checked(object, &trailer, &sha256, bytes);
        if checked.is_ok() {
            file.set_len(length)?;
        }
        Ok(checked)
    }

    fn checked(
        &self,
        object: &KeptObject,
        trailer: &[u8],
        sha256: &str,
        bytes: u64,
    ) -> Result<(), &'static str> {
        let (seal, contents) = Seal::read(trailer).zip(Contents::new(sha256, bytes)).ok_or(NO_SEAL)?;
        let holds = |key: &String| {
            seal.seals(object, &contents, |message, signature| Ed25519Check.verify(key, message, signature))
        };
        self.keys.iter().any(holds).then_some(()).ok_or(NOT_ITS_SEAL)
    }

    fn seal(
        &self,
        object: &KeptObject,
        sha256: &str,
        bytes: u64,
        job: Option<&str>,
    ) -> Result<String, Unkept> {
        let contents =
            Contents::new(sha256, bytes).ok_or_else(|| Unkept::Away("its digest is not one".to_owned()))?;
        let seal = (self.sealer)(object, &contents, job).map_err(|error| match error.code {
            ErrorCode::Forbidden | ErrorCode::InvalidInput => Unkept::Refused(error.message),
            _ => Unkept::Away(error.message),
        })?;
        seal.trailer().ok_or_else(|| Unkept::Away("the control plane answered with no seal".to_owned()))
    }
}

#[cfg(test)]
#[path = "sealed_tests.rs"]
pub(crate) mod tests;
