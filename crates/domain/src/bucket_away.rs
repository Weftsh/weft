//! A team's bucket that does not answer one of its servers (decision 0169).

use crate::server::{Connection, ServerRecord, Standing};
use crate::time::Timestamp;

/// A team's bucket that does not answer a server, as its agent says (decision 0169).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BucketAway {
    /// The first call that said so, by the control plane's clock.
    pub since: Timestamp,
    /// Why, in the agent's last words for it.
    pub why: String,
}

impl ServerRecord {
    /// The team's bucket as not answering it now (decision 0169): only an online server's word counts, its last call
    /// being recent, and a retired server's never does.
    pub fn bucket_away_now(&self, now: Timestamp) -> Option<&BucketAway> {
        let counts = self.standing != Standing::Retired && self.connection(now) == Connection::Online;
        self.bucket_away.as_ref().filter(|_| counts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AgentReport, ServerId, TeamId};

    /// A bucket's silence counts only while the server that said so is online and in the pool: an offline server's word
    /// is old, and a retired one's is no one's concern (decision 0169).
    #[test]
    fn counts_a_bucket_that_does_not_answer_only_on_a_server_that_is_online_and_in_the_pool() {
        let at = Timestamp::from_millis;
        let report = AgentReport::new("0.1.0", None);
        let answers =
            ServerRecord::new(ServerId::parse("srv_1").unwrap(), TeamId::first(), &report, at(10_000));
        let away = BucketAway { since: at(5_000), why: "the store refused to put".into() };
        let record = ServerRecord { bucket_away: Some(away.clone()), ..answers.clone() };
        assert_eq!(record.bucket_away_now(at(69_999)), Some(&away));
        assert_eq!(record.bucket_away_now(at(70_000)), None, "offline");
        let draining = ServerRecord { standing: Standing::Draining, ..record.clone() };
        assert_eq!(draining.bucket_away_now(at(20_000)), Some(&away), "its apps are still there");
        let retired = ServerRecord { standing: Standing::Retired, ..record };
        assert_eq!(retired.bucket_away_now(at(20_000)), None, "retired");
        assert_eq!(answers.bucket_away_now(at(20_000)), None, "it answers");
    }
}
