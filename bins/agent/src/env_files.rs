//! Each revision's variables (the project's, for its environment, when it was built), kept beside its build in
//! `<revision>.env.json`, readable by the agent's user only, so a process restarted after a crash or a rollback runs
//! with the values it was built with, as on Vercel.

use std::collections::BTreeMap;
use std::path::PathBuf;

use super::Apps;

impl Apps {
    /// Keeps a revision's variables for its processes, written atomically and readable by this user only.
    pub(crate) fn save_env(
        &self,
        project: &str,
        revision: &str,
        env: &BTreeMap<String, String>,
    ) -> Result<(), String> {
        let path = self.env_file(project, revision);
        let temp = path.with_extension("json.tmp");
        let written = serde_json::to_vec(env).map_err(std::io::Error::other).and_then(|json| {
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create(true).truncate(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            std::io::Write::write_all(&mut options.open(&temp)?, &json)?;
            std::fs::rename(&temp, &path)
        });
        written.map_err(|e| format!("cannot keep the build's variables: {e}"))
    }

    pub(crate) fn env(&self, project: &str, revision: &str) -> BTreeMap<String, String> {
        std::fs::read(self.env_file(project, revision))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn env_file(&self, project: &str, revision: &str) -> PathBuf {
        self.data_dir.join("builds").join(project).join(format!("{revision}.env.json"))
    }
}
