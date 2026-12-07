//! Where alert mail goes (decision 0100).

use std::future::Future;

use weft_domain::Mail;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MailerError {
    /// The mail server refused this mail for good: an address it will not take, or credentials it will not.
    #[error("the mail server refused the mail: {0}")]
    Refused(String),
    /// The mail server could not be reached, or asked to be tried later.
    #[error("the mail server is unavailable: {0}")]
    Unavailable(String),
}

/// Sends plain-text mail.
///
/// - `send` returns once the mail server has taken the mail: delivered as far as Weft can see. A mail it did not
///   take is an error, and nothing of it was delivered.
/// - The mail arrives as it was given: to its one address, with its subject and its text, whatever characters
///   either holds.
pub trait Mailer: Send + Sync {
    fn send(&self, mail: &Mail) -> impl Future<Output = Result<(), MailerError>> + Send;
}
