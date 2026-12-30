//! Builds kept in the team's own bucket (decision 0046). A build made here is packed (`archive`) into
//! `images/<project>/<revision>.tar.gz` once it is live, on a thread of its own; a server asked to build a
//! revision again (a new data folder, an app placed on it) unpacks that instead of cloning and building, so it
//! runs the very build that was deployed. Which bucket, and its key, come from the control plane with each job,
//! so a bucket connected, changed or disconnected counts from the next one. A revision's variables come with its
//! job, never from the bucket. A bucket that cannot be read is passed over, and so is a build there the control plane
//! did not seal (`sealed`), and the revision is built here; one deployed from a folder, which has no commit to be built
//! from, fails instead (`take_alone`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};
use std::task::{Context, Poll, Wake, Waker};

use weft_adapter_s3::{S3Location, S3Store};
use weft_contracts::{AgentBucket, AgentLogLine, AssignedJob, Work};
use weft_domain::kept::{KeptObject, Whose};
use weft_domain::{DeploySpec, ObjectKey, ProjectId, RevisionId};
use weft_ports::{ObjectStore, StoreError};
use weft_reach::Trust;

use crate::archive::{self, Built, Made};
use crate::bucket_watch::Watched;
use crate::sealed::{Taken, TeamBucket, Unkept};
use crate::{Agent, keeping};

/// What there was to hold of an object.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Held<T = Vec<u8>> {
    Nothing,
    /// It is larger than whoever asked holds. The bucket answered all the same.
    Larger,
    Whole(T),
}

impl<T> Held<T> {
    /// What a store answered that was asked for at most `most` bytes: a larger object is an answer, not a failure.
    fn of(answer: Result<Option<T>, StoreError>, most: u64) -> Result<Self, String> {
        match answer {
            Ok(found) => Ok(found.map_or(Self::Nothing, Self::Whole)),
            Err(refused) if refused.is_too_long(most) => Ok(Self::Larger),
            Err(error) => Err(error.to_string()),
        }
    }
}

/// A bucket as the agent's threads use it: whole files in and out, blocking.
pub(crate) trait Shelf: Send + Sync {
    fn put_file(&self, key: &ObjectKey, from: &Path) -> Result<(), String>;
    /// The object at `key`, whole at `to` where it is at most `most` bytes, and otherwise nothing there: no more than
    /// one past them is written.
    fn get_file(&self, key: &ObjectKey, to: &Path, most: u64) -> Result<Held<()>, String>;
    fn put(&self, key: &ObjectKey, bytes: Vec<u8>) -> Result<(), String>;
    /// The object at `key`, held whole where it is at most `most` bytes, for anyone may have put it there: no more than
    /// one past them is read.
    fn get(&self, key: &ObjectKey, most: u64) -> Result<Held, String>;
    fn delete(&self, key: &ObjectKey) -> Result<(), String>;
    fn list(&self, prefix: &str) -> Result<Vec<ObjectKey>, String>;
}

impl<T: ObjectStore> Shelf for T {
    fn put(&self, key: &ObjectKey, bytes: Vec<u8>) -> Result<(), String> {
        block_on(ObjectStore::put(self, key, bytes)).map_err(|e| e.to_string())
    }

    fn get(&self, key: &ObjectKey, most: u64) -> Result<Held, String> {
        Held::of(block_on(ObjectStore::get_at_most(self, key, most)), most)
    }

    fn delete(&self, key: &ObjectKey) -> Result<(), String> {
        block_on(ObjectStore::delete(self, key)).map_err(|e| e.to_string())
    }

    fn list(&self, prefix: &str) -> Result<Vec<ObjectKey>, String> {
        block_on(ObjectStore::list(self, prefix)).map_err(|e| e.to_string())
    }

    fn put_file(&self, key: &ObjectKey, from: &Path) -> Result<(), String> {
        block_on(ObjectStore::put_file(self, key, from)).map_err(|e| e.to_string())
    }

    fn get_file(&self, key: &ObjectKey, to: &Path, most: u64) -> Result<Held<()>, String> {
        let fetched = block_on(ObjectStore::get_file_at_most(self, key, to, most));
        Held::of(fetched.map(|is_there| is_there.then_some(())), most)
    }
}

/// Opens the team's bucket from what the control plane handed over.
pub(crate) type Opener = Arc<dyn Fn(&AgentBucket) -> Result<Arc<dyn Shelf>, String> + Send + Sync>;

/// Whom calls to the team's bucket take its certificate from (decision 2226): Mozilla's authorities, and where those
/// refuse it, the ones in `roots`, which `SSL_CERT_FILE` names. It is the bucket's alone, so that its warning is logged
/// whether or not the control plane's was.
pub(crate) fn trust(roots: Option<PathBuf>) -> Trust {
    let Some(roots) = roots else { return Trust::default() };
    let file = roots.display().to_string();
    Trust::telling(Some(roots), move || {
        tracing::warn!(
            %file,
            "calls to the team's bucket go by the authority that SSL_CERT_FILE names, as Mozilla's refuse its \
             certificate: whoever runs that authority can read these calls and change their answers"
        );
    })
}

/// Opens the team's bucket over S3, by `trust`: what a server uses.
pub(crate) fn over_s3(trust: Trust) -> Opener {
    Arc::new(move |bucket| s3(bucket, &trust))
}

fn s3(bucket: &AgentBucket, trust: &Trust) -> Result<Arc<dyn Shelf>, String> {
    let location = S3Location {
        endpoint: bucket.endpoint.clone(),
        region: bucket.region.clone(),
        bucket: bucket.bucket.clone(),
    };
    let store = S3Store::new(&location, &bucket.access_key_id, &bucket.secret_access_key, &bucket.prefix);
    store.map(|store| Arc::new(store.trusting(trust)) as Arc<dyn Shelf>).map_err(|e| e.to_string())
}

/// The build of a revision, as the team's bucket keeps it; none where either id is not one.
pub(crate) fn build_of(project: &str, revision: &str) -> Option<KeptObject> {
    let (project, revision) = (ProjectId::parse(project).ok()?, RevisionId::parse(revision).ok()?);
    Some(KeptObject::Build { project, revision })
}

/// Unpacks the revision's build into `workdir` from `bucket`: none where it keeps none, and `Err` says why what it
/// keeps was not taken.
pub(crate) fn take(
    bucket: &TeamBucket,
    project: &str,
    revision: &str,
    workdir: &Path,
) -> Result<Option<Built>, String> {
    let Some(object) = build_of(project, revision) else { return Ok(None) };
    match bucket.take_file(&object, archive::beside(workdir, "tar.gz"))? {
        Taken::Nothing => Ok(None),
        Taken::Sealed(archive) => archive.unpack_build(workdir).map(Some).map_err(|e| e.to_string()),
        Taken::Unsealed(why) => Err(why.to_owned()),
    }
}

/// As `take`, for a revision deployed from a folder (decision 0096), which has no commit to be built from: `Err` says
/// why its build could not be had, and nothing else is to be made in its place.
pub(crate) fn take_alone(
    bucket: Result<Option<&TeamBucket>, String>,
    project: &str,
    revision: &str,
    workdir: &Path,
) -> Result<Built, String> {
    let why = match bucket {
        Ok(Some(bucket)) => match take(bucket, project, revision, workdir) {
            Ok(Some(built)) => return Ok(built),
            Ok(None) => "the bucket does not hold it".to_owned(),
            Err(why) => why,
        },
        Ok(None) => "the team has no bucket connected".to_owned(),
        Err(why) => why,
    };
    Err(format!(
        "it has no commit to build again (it was deployed from a folder, say), so its build can only be taken from the \
         team's bucket, and could not be: {why}"
    ))
}

impl Agent {
    /// The team's bucket, if one is connected and the control plane can be asked.
    pub(crate) fn bucket(&self) -> Option<TeamBucket> {
        self.bucket_now().ok().flatten()
    }

    /// The team's bucket, or none where the team has none; `Err` where the control plane could not be asked which,
    /// or the bucket it names could not be opened. Every call made to it is noted in the bucket's watch, which every
    /// call to the control plane says (decision 0169).
    pub(crate) fn bucket_now(&self) -> Result<Option<TeamBucket>, String> {
        let storage = self
            .client
            .storage()
            .map_err(|e| format!("the control plane could not say which: {}", e.message))?;
        let watch = self.client.bucket_watch();
        watch.names(storage.bucket.as_ref());
        let opened = storage.bucket.map(|bucket| (self.buckets)(&bucket)).transpose()?;
        let (keys, client) = (storage.keys, self.client.clone());
        Ok(opened.map(|shelf| {
            let shelf = Arc::new(Watched { shelf, watch });
            let sealer = Arc::new(move |object: &_, contents: &_, job: Option<&str>| {
                client.seal(object, contents, job)
            });
            TeamBucket::new(shelf, keys, sealer)
        }))
    }

    /// The revision's build, unpacked into `workdir` from the team's bucket, when it is kept there as the control plane
    /// sealed it. Any other is left there, and the revision built here instead.
    pub(crate) fn restore(&self, project: &str, revision: &str, workdir: &Path) -> Option<Built> {
        let bucket = self.bucket()?;
        let taken = take(&bucket, project, revision, workdir).transpose()?;
        match &taken {
            Ok(_) => self.took(&bucket, project, revision),
            Err(why) => {
                let text =
                    format!("could not take the build from the team's bucket, so it is built here: {why}");
                self.note(project, revision, &text);
            }
        }
        taken.ok()
    }

    /// The build of a revision deployed from a folder, unpacked into `workdir` from the team's bucket as `restore` does,
    /// or why it could not be: there is nothing to build it from here.
    pub(crate) fn restore_alone(
        &self,
        project: &str,
        revision: &str,
        workdir: &Path,
    ) -> Result<Built, String> {
        let bucket = self.bucket_now();
        let asked = bucket.as_ref().map(Option::as_ref).map_err(String::clone);
        let built = take_alone(asked, project, revision, workdir)?;
        if let Ok(Some(bucket)) = &bucket {
            self.took(bucket, project, revision);
        }
        Ok(built)
    }

    /// Says that the revision's build came from `bucket`, which holds it sealed.
    fn took(&self, bucket: &TeamBucket, project: &str, revision: &str) {
        self.note(project, revision, "took the build from the team's bucket: nothing was cloned or built");
        keeping::kept(&self.config.data_dir, project, revision, bucket.only_key());
    }

    /// Packs the job's build, made here, and sends it to the team's bucket on a thread of its own. A build the bucket
    /// does not take waits on this server, and is sent again each minute (`keeping`).
    pub(crate) fn keep(&self, job: &AssignedJob, made: Made) {
        let Work::Build { project, revision, .. } = &job.work else { return };
        let bucket = match self.bucket_now() {
            Ok(Some(bucket)) => Ok(bucket),
            Ok(None) => return,
            Err(reason) => Err(reason),
        };
        let data_dir = self.config.data_dir.clone();
        let (project, revision, job) = (project.clone(), revision.clone(), job.id.clone());
        let (one, notes) = (Arc::clone(&self.keeping.one), self.apps.notes());
        self.beside.start(move || {
            let _one_at_a_time = one.lock().unwrap_or_else(PoisonError::into_inner);
            let bucket = bucket.as_ref().map_err(String::clone);
            let text = match keeping::keep(bucket, &data_dir, (&project, &revision), &made, Some(&job)) {
                Ok(()) => "kept this build in the team's bucket, for any server that lacks it".to_owned(),
                Err(reason) => format!("could not keep this build in the team's bucket: {reason}"),
            };
            notes.lock().unwrap_or_else(PoisonError::into_inner).push(line(&project, &revision, &text));
        });
    }

    /// Packs the job's build, made here ahead of the server that runs it, and sends it to the team's bucket before
    /// it returns: a prebuild is reported only once its build is there (decision 0094).
    pub(crate) fn keep_now(&self, job: &AssignedJob, made: Made) -> Result<(), String> {
        let Work::Build { project, revision, .. } = &job.work else { return Err("not a build".to_owned()) };
        let bucket = self.bucket().ok_or("the team's bucket is not connected, or cannot be opened")?;
        let object = build_of(project, revision).ok_or("the revision makes no key in the bucket")?;
        let builds = self.config.data_dir.join("builds").join(project);
        let _one_at_a_time = self.keeping.one.lock().unwrap_or_else(PoisonError::into_inner);
        pack_and_put(&bucket, &object, &builds, made, Some(&job.id)).map_err(|e| e.to_string())
    }

    pub(crate) fn note(&self, project: &str, revision: &str, text: &str) {
        self.apps.notes().lock().unwrap_or_else(PoisonError::into_inner).push(line(project, revision, text));
    }
}

/// Packs `object`, the build of a revision in `builds` (its checkout and the deploy spec beside it), which `job` made
/// where it is named, and keeps it in `bucket`.
pub(crate) fn pack_and_put(
    bucket: &TeamBucket,
    object: &KeptObject,
    builds: &Path,
    made: Made,
    job: Option<&str>,
) -> Result<(), Unkept> {
    let Whose::Revision(revision) = object.of() else {
        return Err(Unkept::Refused("not a build".to_owned()));
    };
    let workdir = builds.join(revision.as_str());
    let packed = archive::beside(&workdir, "keeping.tar.gz");
    let kept = std::fs::read(builds.join(format!("{revision}.deploy.json")))
        .and_then(|json| serde_json::from_slice::<DeploySpec>(&json).map_err(std::io::Error::other))
        .and_then(|spec| {
            archive::pack(&workdir, &Built { commit: made.commit, note: made.note, spec }, &packed)
        })
        .map_err(|error| match error.kind() {
            // What no server could take back is not kept, now or later.
            std::io::ErrorKind::InvalidData => Unkept::Unfit(error.to_string()),
            _ => Unkept::Away(error.to_string()),
        })
        .and_then(|()| bucket.keep_file(object, &packed, job));
    let _ = std::fs::remove_file(&packed);
    kept
}

/// A line the agent writes in the revision's log, beside its build's.
pub(crate) fn line(project: &str, revision: &str, text: &str) -> AgentLogLine {
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    AgentLogLine {
        project: project.to_owned(),
        revision: revision.to_owned(),
        process: "build".to_owned(),
        at: u64::try_from(at.as_millis()).unwrap_or(u64::MAX),
        text: text.to_owned(),
    }
}

/// Runs `future` to its end on this thread, sleeping while it waits: the agent's threads are not async.
fn block_on<F: std::future::Future>(future: F) -> F::Output {
    struct Unpark(std::thread::Thread);
    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(output) => return output,
            Poll::Pending => std::thread::park(),
        }
    }
}

#[cfg(test)]
#[path = "shelf_trust_tests.rs"]
mod trust_tests;
