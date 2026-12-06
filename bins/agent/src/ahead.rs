//! A prebuild (decision 0094): a deploy built here, on one of the team's build servers, for the server its app is
//! placed on. It is built as any build is (the project's rules may skip it), kept in the team's bucket before it is
//! reported, and nothing of it runs here: once it is in the bucket, its checkout and deploy spec go, and its
//! variables were never kept. What the build keeps for the next one stays, so the next build here starts from it.

use std::path::Path;

use weft_contracts::{AssignedJob, Work};

use crate::Agent;
use crate::work::Worked;

impl Agent {
    /// Builds the job's revision into `workdir` and keeps it in the team's bucket. A build kept nowhere still ends
    /// well: the server that runs it finds nothing in the bucket and builds it itself.
    pub(crate) fn build_ahead(
        &self,
        job: &AssignedJob,
        workdir: &Path,
        log: &Path,
        worked: &mut Worked,
    ) -> Result<(), String> {
        let Work::Build { project, revision, .. } = &job.work else { return Err("not a build".to_owned()) };
        worked.fresh = true;
        let built = self.build_here(job, workdir, log, worked);
        let spec = match built {
            Ok(Some(spec)) => spec,
            other => {
                let _ = std::fs::remove_dir_all(workdir);
                return other.map(|_| ());
            }
        };
        worked.running = Some(weft_domain::Running::of(&spec));
        let saved = self.config.data_dir.join("builds").join(project).join(format!("{revision}.deploy.json"));
        let kept = serde_json::to_vec_pretty(&spec)
            .map_err(|e| e.to_string())
            .and_then(|json| std::fs::write(&saved, json).map_err(|e| e.to_string()))
            .and_then(|()| self.keep_now(job, worked.built.clone()));
        let server = &self.config.server;
        let text = match kept {
            Ok(()) => {
                format!("built ahead on {server} and kept in the team's bucket, for the server that runs it")
            }
            Err(reason) => format!(
                "built ahead on {server}, but it could not be kept in the team's bucket, so the server that runs it \
                 builds it again: {reason}"
            ),
        };
        self.note(project, revision, &text);
        let _ = std::fs::remove_dir_all(workdir);
        let _ = std::fs::remove_file(&saved);
        Ok(())
    }
}
