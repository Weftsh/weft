//! `WEFT_SMTP_URL`, `WEFT_ALERTS_FROM` and `WEFT_SMTP_CA` (decision 0100): the relay alerts are mailed through, the
//! address they are sent from, and a PEM file of certificates trusted beside Mozilla's (a company's own relay).
//! The URL holds the relay's password: it is never printed, and an error names the setting, never its value.

use weft_adapter_smtp::SmtpMailer;
use weft_domain::EmailAddress;

/// The relay the settings name, and a line for the control plane's log saying where mail goes; `None` when neither
/// `WEFT_SMTP_URL` nor `WEFT_ALERTS_FROM` is set, and alerts stay in the activity log.
pub fn mailer(
    get: impl Fn(&str) -> Option<String>,
    read: impl Fn(&str) -> std::io::Result<Vec<u8>>,
) -> Result<Option<(SmtpMailer, String)>, String> {
    let set = |key: &str| get(key).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
    let (url, from) = match (set("WEFT_SMTP_URL"), set("WEFT_ALERTS_FROM")) {
        (None, None) => return Ok(None),
        (Some(url), Some(from)) => (url, from),
        (Some(_), None) => {
            return Err(
                "WEFT_SMTP_URL is set without WEFT_ALERTS_FROM, the address alerts are sent from".to_owned()
            );
        }
        (None, Some(_)) => {
            return Err(
                "WEFT_ALERTS_FROM is set without WEFT_SMTP_URL, the relay alerts are sent through".to_owned()
            );
        }
    };
    let from = EmailAddress::parse(&from).map_err(|e| format!("WEFT_ALERTS_FROM: {e}"))?;
    let roots = set("WEFT_SMTP_CA")
        .map(|path| read(&path).map_err(|e| format!("WEFT_SMTP_CA could not be read from {path}: {e}")))
        .transpose()?;
    let mailer = SmtpMailer::new(&url, &from, roots.as_deref()).map_err(|e| e.to_string())?;
    let said = format!("alerts are mailed through {} from {from}", mailer.relay());
    Ok(Some((mailer, said)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(vars: &[(&str, &str)]) -> Result<Option<String>, String> {
        let get = |name: &str| vars.iter().find(|(k, _)| *k == name).map(|(_, v)| (*v).to_owned());
        let no_file = |_: &str| Err(std::io::Error::from(std::io::ErrorKind::NotFound));
        mailer(get, no_file).map(|found| found.map(|(_, said)| said))
    }

    #[test]
    fn mails_with_both_settings_and_sends_nothing_with_neither() {
        assert_eq!(read(&[]), Ok(None));
        let said = read(&[
            ("WEFT_SMTP_URL", "smtps://weft:hunter2@smtp.example.com"),
            ("WEFT_ALERTS_FROM", "alerts@weft.example"),
        ]);
        assert_eq!(
            said,
            Ok(Some("alerts are mailed through smtp.example.com:465 from alerts@weft.example".to_owned()))
        );
    }

    #[test]
    fn refuses_one_without_the_other_and_never_shows_the_password() {
        let url_alone = read(&[("WEFT_SMTP_URL", "smtps://weft:hunter2@smtp.example.com")]).unwrap_err();
        assert!(url_alone.contains("WEFT_ALERTS_FROM") && !url_alone.contains("hunter2"), "{url_alone}");
        assert!(read(&[("WEFT_ALERTS_FROM", "alerts@weft.example")]).unwrap_err().contains("WEFT_SMTP_URL"));
        let clear = read(&[
            ("WEFT_SMTP_URL", "http://weft:hunter2@smtp.example.com"),
            ("WEFT_ALERTS_FROM", "alerts@weft.example"),
        ])
        .unwrap_err();
        assert!(clear.contains("never sent in the clear") && !clear.contains("hunter2"), "{clear}");
        let ca = read(&[
            ("WEFT_SMTP_URL", "smtp://weft:hunter2@smtp.example.com"),
            ("WEFT_ALERTS_FROM", "alerts@weft.example"),
            ("WEFT_SMTP_CA", "/etc/weft/missing.pem"),
        ])
        .unwrap_err();
        assert!(ca.starts_with("WEFT_SMTP_CA could not be read from /etc/weft/missing.pem"), "{ca}");
    }
}
