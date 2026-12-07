//! The DNS-01 values this router proves the previews wildcard with, published through the agent beside it
//! (decision 0101): the router holds no token, so it hands each value to its agent over the agent's socket, and the
//! agent has the control plane publish it where Weft's names are published, answering once it is there.

use weft_contracts::{AgentAnswer, AgentCommand};
use weft_ports::{CertError, Dns01, Publishing};

use crate::lifecycle::AgentLink;

/// Values published through the agent at the other end of `0`.
pub(crate) struct ThroughAgent<'a>(pub(crate) &'a dyn AgentLink);

impl Dns01 for ThroughAgent<'_> {
    fn publish<'a>(&'a self, name: &'a str, value: &'a str) -> Publishing<'a, Result<(), CertError>> {
        Box::pin(async move {
            let command = AgentCommand::Publish { name: name.to_owned(), value: value.to_owned() };
            match self.0.send(command).await {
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
            if let Ok(AgentAnswer::Failed { reason }) | Err(reason) = self.0.send(command).await {
                eprintln!("the DNS-01 value at {name} was not taken back: {reason}");
            }
        })
    }
}
