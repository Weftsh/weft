//! Mail in memory: what was sent, for tests to read, and a way to have the next send refused. Clones share both.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use weft_domain::Mail;
use weft_ports::{Mailer, MailerError};

use crate::lock;

#[derive(Debug, Clone, Default)]
pub struct MemoryMailer {
    sent: Arc<Mutex<Vec<Mail>>>,
    refuse_next: Arc<AtomicBool>,
}

impl MemoryMailer {
    /// Every mail sent so far, in order.
    pub fn sent(&self) -> Vec<Mail> {
        lock(&self.sent).clone()
    }

    /// Forgets what was sent so far.
    pub fn forget(&self) {
        lock(&self.sent).clear();
    }

    /// The next mail is refused, and nothing of it sent.
    pub fn refuse_next(&self) {
        self.refuse_next.store(true, Ordering::SeqCst);
    }
}

impl Mailer for MemoryMailer {
    async fn send(&self, mail: &Mail) -> Result<(), MailerError> {
        if self.refuse_next.swap(false, Ordering::SeqCst) {
            return Err(MailerError::Refused(format!("550 {} is not taken here", mail.to)));
        }
        lock(&self.sent).push(mail.clone());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl weft_testkit::mailer::Inbox for MemoryMailer {
        fn delivered(&self) -> Vec<Mail> {
            self.sent()
        }

        fn refuse_next(&self) {
            MemoryMailer::refuse_next(self);
        }
    }

    weft_testkit::mailer_contract!({
        let mailer = MemoryMailer::default();
        (mailer.clone(), mailer)
    });
}
