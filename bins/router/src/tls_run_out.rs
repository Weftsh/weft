//! Certificates that ran out for names this server no longer serves, removed from disk with their keys. A name gone for
//! a while keeps its certificate for as long as it is in force: brought back, it is served at once.

use std::sync::PoisonError;

use weft_domain::Timestamp;

use super::tls_keep::file_for;
use super::{Certificates, Problem};

impl Certificates {
    /// Forgets what ran out by `now` and is for none of `hosts`, nor for `wildcard`; says what it could not remove.
    /// Every certificate on disk was read at the start, so only one that ran out is looked for there. A table read
    /// as naming nothing costs no name its certificate: one that ran out is asked for again in any case.
    pub(super) fn forget_run_out(
        &self,
        hosts: &[String],
        wildcard: Option<&str>,
        now: Timestamp,
    ) -> Vec<Problem> {
        let mut loaded = self.loaded.write().unwrap_or_else(PoisonError::into_inner);
        let served = |name: &str| wildcard == Some(name) || hosts.iter().any(|host| host == name);
        let gone: Vec<String> = loaded
            .iter()
            .filter(|(name, cert)| cert.not_after <= now && !served(name))
            .map(|(name, _)| name.clone())
            .collect();
        let mut problems = Vec::new();
        for name in gone {
            loaded.remove(&name);
            match std::fs::remove_file(self.dir.join(file_for(&name))) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    let why = format!("it ran out and could not be removed: {error}");
                    problems.push(Problem { host: name, why });
                }
                _ => {}
            }
        }
        problems
    }
}

#[cfg(test)]
#[path = "tls_run_out_tests.rs"]
mod tests;
