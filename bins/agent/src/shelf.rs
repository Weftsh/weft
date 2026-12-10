//! Builds kept in the team's own bucket (decision 0046). A build made here is packed (`archive`) into
//! `images/<project>/<revision>.tar.gz` once it is live, on a thread of its own; a server asked to build a
//! revision again (a new data folder, an app placed on it) unpacks that instead of cloning and building, so it
//! runs the very build that was deployed. Which bucket, and its key, come from the control plane with each job,
//! so a bucket connected, changed or disconnected counts from the next one. A revision's variables come with its
//! job, never from the bucket. A bucket that cannot be read is passed over, and the revision is built here.

use std::path::Path;
use std::sync::{Arc, PoisonError};
use std::task::{Context, Poll, Wake, Waker};

use weft_adapter_s3::{S3Location, S3Store};
use weft_contracts::{AgentBucket, AgentLogLine, AssignedJob, Work};
use weft_domain::{BucketArea, DeploySpec, ObjectKey};
use weft_ports::ObjectStore;

use crate::archive::{self, Built, Made};
use crate::bucket_watch::Watched;
use crate::{Agent, keeping};

/// A bucket as the agent's threads use it: whole files in and out, blocking.
pub(crate) trait Shelf: Send + Sync {
    fn put_file(&self, key: &ObjectKey, from: &Path) -> Result<(), String>;
    fn get_file(&self, key: &ObjectKey, to: &Path) -> Result<bool, String>;
    fn put(&self, key: &ObjectKey, bytes: Vec<u8>) -> Result<(), String>;
    fn get(&self, key: &ObjectKey) -> Result<Option<Vec<u8>>, String>;
    fn delete(&self, key: &ObjectKey) -> Result<(), String>;
    fn list(&self, prefix: &str) -> Result<Vec<ObjectKey>, String>;
}

impl<T: ObjectStore> Shelf for T {
    fn put(&self, key: &ObjectKey, bytes: Vec<u8>) -> Result<(), String> {
        block_on(ObjectStore::put(self, key, bytes)).map_err(|e| e.to_string())
    }

    fn get(&self, key: &ObjectKey) -> Result<Option<Vec<u8>>, String> {
        block_on(ObjectStore::get(self, key)).map_err(|e| e.to_string())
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

    fn get_file(&self, key: &ObjectKey, to: &Path) -> Result<bool, String> {
        block_on(ObjectStore::get_file(self, key, to)).map_err(|e| e.to_string())
    }
}

/// Opens the team's bucket from what the control plane handed over.
pub(crate) type Opener = Box<dyn Fn(&AgentBucket) -> Result<Arc<dyn Shelf>, String> + Send + Sync>;

/// The team's bucket over S3: what a server uses.
pub(crate) fn s3(bucket: &AgentBucket) -> Result<Arc<dyn Shelf>, String> {
    let location = S3Location {
        endpoint: bucket.endpoint.clone(),
        region: bucket.region.clone(),
        bucket: bucket.bucket.clone(),
    };
    let store = S3Store::new(&location, &bucket.access_key_id, &bucket.secret_access_key, &bucket.prefix);
    store.map(|store| Arc::new(store) as Arc<dyn Shelf>).map_err(|e| e.to_string())
}

/// Where a revision's build is kept.
pub(crate) fn key(project: &str, revision: &str) -> Option<ObjectKey> {
    ObjectKey::new(BucketArea::Images, &format!("{project}/{revision}.tar.gz")).ok()
}

impl Agent {
    /// The team's bucket, if one is connected and the control plane can be asked.
    pub(crate) fn bucket(&self) -> Option<Arc<dyn Shelf>> {
        self.bucket_now().ok().flatten()
    }

    /// The team's bucket, or none where the team has none; `Err` where the control plane could not be asked which,
    /// or the bucket it names could not be opened. Every call made to it is noted in the bucket's watch, which every
    /// call to the control plane says (decision 0169).
    pub(crate) fn bucket_now(&self) -> Result<Option<Arc<dyn Shelf>>, String> {
        let storage = self
            .client
            .storage()
            .map_err(|e| format!("the control plane could not say which: {}", e.message))?;
        let watch = self.client.bucket_watch();
        watch.names(storage.bucket.as_ref());
        let opened = storage.bucket.map(|bucket| (self.buckets)(&bucket)).transpose()?;
        Ok(opened.map(|shelf| Arc::new(Watched { shelf, watch }) as Arc<dyn Shelf>))
    }

    /// The revision's build, unpacked into `workdir` from the team's bucket, when it is kept there.
    pub(crate) fn restore(&self, project: &str, revision: &str, workdir: &Path) -> Option<Built> {
        let (bucket, key) = (self.bucket()?, key(project, revision)?);
        let download = archive::beside(workdir, "tar.gz");
        let taken = bucket.get_file(&key, &download).and_then(|found| {
            found.then(|| archive::unpack(&download, workdir).map_err(|e| e.to_string())).transpose()
        });
        let _ = std::fs::remove_file(&download);
        match taken {
            Ok(Some(built)) => {
                self.note(
                    project,
                    revision,
                    "took the build from the team's bucket: nothing was cloned or built",
                );
                Some(built)
            }
            Ok(None) => None,
            Err(reason) => {
                let text =
                    format!("could not take the build from the team's bucket, so it is built here: {reason}");
                self.note(project, revision, &text);
                None
            }
        }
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
        let (project, revision, one, notes) =
            (project.clone(), revision.clone(), Arc::clone(&self.keeping.one), self.apps.notes());
        std::thread::spawn(move || {
            let _one_at_a_time = one.lock().unwrap_or_else(PoisonError::into_inner);
            let bucket = bucket.as_deref().map_err(String::clone);
            let text = match keeping::keep(bucket, &data_dir, &project, &revision, &made) {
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
        let key = key(project, revision).ok_or("the revision makes no key in the bucket")?;
        let builds = self.config.data_dir.join("builds").join(project);
        let _one_at_a_time = self.keeping.one.lock().unwrap_or_else(PoisonError::into_inner);
        pack_and_put(&*bucket, &key, &builds, revision, made)
    }

    pub(crate) fn note(&self, project: &str, revision: &str, text: &str) {
        self.apps.notes().lock().unwrap_or_else(PoisonError::into_inner).push(line(project, revision, text));
    }
}

/// Packs the build of `revision` in `builds` (its checkout and the deploy spec beside it) and puts it in `bucket`.
pub(crate) fn pack_and_put(
    bucket: &dyn Shelf,
    key: &ObjectKey,
    builds: &Path,
    revision: &str,
    made: Made,
) -> Result<(), String> {
    let workdir = builds.join(revision);
    let packed = archive::beside(&workdir, "keeping.tar.gz");
    let kept = std::fs::read(builds.join(format!("{revision}.deploy.json")))
        .map_err(|e| e.to_string())
        .and_then(|json| serde_json::from_slice::<DeploySpec>(&json).map_err(|e| e.to_string()))
        .and_then(|spec| {
            let built = Built { commit: made.commit, note: made.note, spec };
            archive::pack(&workdir, &built, &packed).map_err(|e| e.to_string())
        })
        .and_then(|()| bucket.put_file(key, &packed));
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
