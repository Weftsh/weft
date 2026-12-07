//! `Mailer` over SMTP with lettre (decision 0100): one relay, named by `WEFT_SMTP_URL`, any provider's (SES,
//! Postmark, Resend, Mailgun, a company's own). `smtps://` speaks TLS from its first byte (port 465 unless named);
//! `smtp://` is upgraded with STARTTLS (port 587 unless named) and refused rather than sent in the clear. The relay's
//! certificate is checked against Mozilla's roots and any the operator adds (a company's own authority). The password
//! in the URL is never shown: not in Debug output, not in an error.

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use lettre::message::header::{ContentTransferEncoding, ContentType};
use lettre::message::{Body, Mailbox};
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Certificate, CertificateStore, Tls, TlsParameters};
use lettre::transport::smtp::extension::ClientId;
use lettre::{Address, AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use weft_domain::{EmailAddress, Mail};
use weft_ports::{Mailer, MailerError};

/// How long one exchange with the relay may take: every address a team may name, each this long, is well inside an
/// alert's lease (`ALERT_LEASE`).
const TIME_LIMIT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SmtpSettingsError {
    #[error("WEFT_SMTP_URL is not a URL: smtps://user:password@host:465, or smtp://user:password@host:587")]
    NotAUrl,
    #[error(
        "WEFT_SMTP_URL must start smtps:// (TLS from the start, port 465) or smtp:// (upgraded with STARTTLS, \
         port 587); mail is never sent in the clear"
    )]
    Scheme,
    #[error("WEFT_SMTP_URL names no host")]
    NoHost,
    #[error("{0} is not an address a mail server takes as the sender")]
    From(String),
    #[error("the certificates to trust for the mail server could not be read: {0}")]
    Roots(String),
    #[error("TLS for the mail server could not be set up: {0}")]
    Tls(String),
}

/// Sends each mail through one relay, as "Weft" at the operator's address.
pub struct SmtpMailer {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
    /// The sender's domain, for each mail's id and the name the relay is greeted with.
    domain: String,
    /// `host:port`, which errors name; never the user or password.
    relay: String,
}

impl fmt::Debug for SmtpMailer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SmtpMailer")
            .field("relay", &self.relay)
            .field("from", &self.from.email.to_string())
            .finish_non_exhaustive()
    }
}

impl SmtpMailer {
    /// The relay mail goes to, `host:port`, which says nothing secret.
    pub fn relay(&self) -> &str {
        &self.relay
    }

    /// A mailer for the relay `url` names, sending as `from`, trusting the PEM certificates in `roots` beside
    /// Mozilla's. Nothing is sent until the first mail.
    pub fn new(url: &str, from: &EmailAddress, roots: Option<&[u8]>) -> Result<Self, SmtpSettingsError> {
        let parsed = url::Url::parse(url).map_err(|_| SmtpSettingsError::NotAUrl)?;
        let (wrapped, usual_port) = match parsed.scheme() {
            "smtps" => (true, 465),
            "smtp" => (false, 587),
            _ => return Err(SmtpSettingsError::Scheme),
        };
        let host =
            parsed.host_str().map(|h| h.trim_start_matches('[').trim_end_matches(']')).unwrap_or_default();
        if host.is_empty() {
            return Err(SmtpSettingsError::NoHost);
        }
        let port = parsed.port().unwrap_or(usual_port);
        let mut tls =
            TlsParameters::builder(host.to_owned()).certificate_store(CertificateStore::WebpkiRoots);
        if let Some(pem) = roots {
            let added = Certificate::from_pem(pem).map_err(|e| SmtpSettingsError::Roots(e.to_string()))?;
            tls = tls.add_root_certificate(added);
        }
        let tls = tls.build_rustls().map_err(|e| SmtpSettingsError::Tls(e.to_string()))?;
        let sender: Address = from.as_str().parse().map_err(|_| SmtpSettingsError::From(from.to_string()))?;
        let domain = sender.domain().to_owned();
        let mut builder = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(host)
            .port(port)
            .tls(if wrapped { Tls::Wrapper(tls) } else { Tls::Required(tls) })
            .timeout(Some(TIME_LIMIT))
            .hello_name(ClientId::Domain(domain.clone()));
        let user = percent_decoded(parsed.username());
        if !user.is_empty() {
            builder =
                builder.credentials(Credentials::new(user, percent_decoded(parsed.password().unwrap_or(""))));
        }
        Ok(Self {
            transport: builder.build(),
            from: Mailbox::new(Some("Weft".to_owned()), sender),
            domain,
            relay: format!("{host}:{port}"),
        })
    }

    fn message(&self, mail: &Mail) -> Result<Message, MailerError> {
        let refused = |why: String| MailerError::Refused(format!("{}: {why}", mail.to));
        let to: Address = mail.to.as_str().parse().map_err(|_| refused("not an address".to_owned()))?;
        // Base64 keeps the text as it was, whatever its characters and however long its lines.
        let body = Body::new_with_encoding(mail.text.clone(), ContentTransferEncoding::Base64)
            .map_err(|_| refused("its text could not be encoded".to_owned()))?;
        Message::builder()
            .from(self.from.clone())
            .to(Mailbox::new(None, to))
            .subject(mail.subject.clone())
            .message_id(Some(message_id(&self.domain)))
            .header(ContentType::TEXT_PLAIN)
            .body(body)
            .map_err(|e| refused(e.to_string()))
    }
}

impl Mailer for SmtpMailer {
    async fn send(&self, mail: &Mail) -> Result<(), MailerError> {
        let message = self.message(mail)?;
        match self.transport.send(message).await {
            Ok(_) => Ok(()),
            Err(error) if error.is_permanent() => {
                Err(MailerError::Refused(format!("{}: {error}", self.relay)))
            }
            Err(error) => Err(MailerError::Unavailable(format!("{}: {error}", self.relay))),
        }
    }
}

/// A mail's id, unique to this process and moment, at the sender's domain.
fn message_id(domain: &str) -> String {
    static SENT: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or_default();
    let count = SENT.fetch_add(1, Ordering::Relaxed);
    format!("<{nanos:x}.{count:x}.{:x}.weft@{domain}>", std::process::id())
}

/// A URL's user or password as it was before it was put in the URL: `%40` back to `@`.
fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        let hex = text.get(at + 1..at + 3).and_then(|h| u8::from_str_radix(h, 16).ok());
        match (byte, hex) {
            (b'%', Some(decoded)) => {
                out.push(decoded);
                at += 3;
            }
            _ => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod stand_in;
#[cfg(test)]
mod tests;
