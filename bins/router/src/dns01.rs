//! The DNS-01 values this router proves the previews wildcard with, published through the agent beside it
//! (decision 0101): the router holds no token, so it hands each value to its agent over the agent's socket, and the
//! agent has the control plane publish it where Weft's names are published, answering once it is there. An agent that
//! never answers is given up on: every certificate on the server waits behind the one being asked for.

use std::time::Duration;

use weft_contracts::{AgentAnswer, AgentCommand};
use weft_ports::{CertError, Dns01, Publishing};

use crate::lifecycle::AgentLink;

/// How long the agent has to answer: longer than it waits for the control plane itself, asked twice.
const ANSWERS_WITHIN: Duration = Duration::from_secs(120);

/// What the agent answers `command`, waited for no longer than `limit`. Only here: a freeze or a wake given up on
/// would let the next command to the same app overtake it (`specs/tla/FreezeWake.tla`).
async fn asked(agent: &dyn AgentLink, command: AgentCommand, limit: Duration) -> Result<AgentAnswer, String> {
    let answered = tokio::time::timeout(limit, agent.send(command)).await;
    answered.unwrap_or_else(|_ran_out| Err(format!("the agent did not answer within {} s", limit.as_secs())))
}

/// Values published through the agent at the other end of `0`.
pub(crate) struct ThroughAgent<'a>(pub(crate) &'a dyn AgentLink);

impl Dns01 for ThroughAgent<'_> {
    fn publish<'a>(&'a self, name: &'a str, value: &'a str) -> Publishing<'a, Result<(), CertError>> {
        Box::pin(async move {
            let command = AgentCommand::Publish { name: name.to_owned(), value: value.to_owned() };
            match asked(self.0, command, ANSWERS_WITHIN).await {
                Ok(AgentAnswer::Done) => Ok(()),
                Ok(AgentAnswer::Failed { reason }) | Err(reason) => Err(CertError::Unavailable(reason)),
                Ok(other) => Err(CertError::Unavailable(format!("the agent answered {other:?}"))),
            }
        })
    }

    fn take_back<'a>(&'a self, name: &'a str, value: &'a str) -> Publishing<'a, ()> {
        Box::pin(async move {
            let command = AgentCommand::TakeBack { name: name.to_owned(), value: value.to_owned() };
            // A value not taken back now runs out with its lease on the control plane.
            let answered = asked(self.0, command, ANSWERS_WITHIN).await;
            if let Ok(AgentAnswer::Failed { reason }) | Err(reason) = answered {
                eprintln!("the DNS-01 value at {name} was not taken back: {reason}");
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An agent that takes every command and answers none.
    struct Silent;

    impl AgentLink for Silent {
        fn send(
            &self,
            _command: AgentCommand,
        ) -> std::pin::Pin<Box<dyn Future<Output = Result<AgentAnswer, String>> + Send + '_>> {
            Box::pin(std::future::pending())
        }
    }

    #[tokio::test]
    async fn gives_up_on_an_agent_that_never_answers() {
        let command =
            AgentCommand::Publish { name: "_acme-challenge.weft.test".to_owned(), value: "value".to_owned() };
        let answered = asked(&Silent, command, Duration::from_millis(5)).await;
        assert!(answered.is_err_and(|why| why.contains("did not answer")));
    }
}
