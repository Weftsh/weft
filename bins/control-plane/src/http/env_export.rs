//! Split-channel encrypted `.env` export (decision 0200): email ciphertext, HTTP returns only the one-time key.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use weft_adapter_crypto::{
    decrypt_command, encode_blob_base64, encrypt_aes256_cbc_pbkdf2, one_time_passphrase,
};
use weft_contracts::{EnvExported, ErrorCode, ExportEnv};
use weft_domain::{EnvTarget, Mail, Timestamp};
use weft_ports::Mailer;

use super::Team;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// Export: twenty successful mails a minute per control plane (decision 0200).
const EXPORT_A_MINUTE: u32 = 20;

struct PerMinute {
    minute: AtomicU32,
    count: AtomicU32,
}

impl PerMinute {
    fn allow(&self, most: u32, now: Timestamp) -> bool {
        let minute = (now.as_millis() / 60_000) as u32;
        let current = self.minute.load(Ordering::Relaxed);
        if current != minute {
            self.minute.store(minute, Ordering::Relaxed);
            self.count.store(0, Ordering::Relaxed);
        }
        let n = self.count.fetch_add(1, Ordering::Relaxed);
        n < most
    }

    #[cfg(test)]
    fn reset(&self) {
        self.minute.store(0, Ordering::Relaxed);
        self.count.store(0, Ordering::Relaxed);
    }
}

static EXPORT_SEEN: PerMinute = PerMinute { minute: AtomicU32::new(0), count: AtomicU32::new(0) };

/// Free the process-wide export quota before a test that exports.
#[cfg(test)]
pub(super) fn clear_export_quota() {
    EXPORT_SEEN.reset();
}

pub(super) async fn export<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
    body: Result<Json<ExportEnv>, JsonRejection>,
) -> Result<Json<EnvExported>, Failure> {
    let Json(input) = body?;
    let target = EnvTarget::parse(&input.environment)
        .map_err(|e| Failure::new(ErrorCode::InvalidInput, e.to_string()))?;
    let project = state.projects().get(&team, &name).await?;

    if !EXPORT_SEEN.allow(EXPORT_A_MINUTE, state.clock.now()) {
        return Err(Failure::new(
            ErrorCode::RateLimited,
            "export is limited to twenty a minute for this control plane; try again shortly",
        ));
    }

    let Some(mailer) = state.mailer.as_ref() else {
        return Err(Failure::new(
            ErrorCode::Unavailable,
            "email is not configured on this control plane: set the SMTP relay to export encrypted variables",
        ));
    };

    let addresses =
        state.alerts().list(&team).await.map_err(|e| Failure::new(ErrorCode::Unavailable, e.to_string()))?;
    let Some(to) = addresses.into_iter().find(|a| a.confirmed()) else {
        return Err(Failure::new(
            ErrorCode::InvalidInput,
            "add and confirm a team alert address first (`weft alerts add`): export emails the encrypted file there",
        ));
    };

    let values = state.env_vars().values_for_build(&project.id, target).await?;
    let variable_count = values.len() as u32;
    let project_name = project.name.to_string();
    let dotenv = format_dotenv(&project_name, target, &values);
    let key = one_time_passphrase();
    let blob = encrypt_aes256_cbc_pbkdf2(dotenv.as_bytes(), &key)
        .map_err(|e| Failure::new(ErrorCode::Internal, e))?;
    // Never put `key` in the email subject or body.
    let filename = format!("{project_name}-{target}.env.enc");
    let b64 = encode_blob_base64(&blob);
    let mail = Mail {
        to: to.address.clone(),
        subject: format!("Weft encrypted env: {filename}"),
        text: format!(
            "Encrypted environment variables for project {project_name} ({target}).\n\n\
             Save the block below as {filename}, then decrypt with the one-time key shown once in the dashboard \
             or CLI (that key was never emailed).\n\n\
             -----BEGIN WEFT ENV ENC-----\n{b64}\n-----END WEFT ENV ENC-----\n"
        ),
    };
    Mailer::send(mailer.as_ref(), &mail)
        .await
        .map_err(|e| Failure::new(ErrorCode::Unavailable, e.to_string()))?;

    let sent_to_masked_email = mask_email(to.address.as_str());
    let decrypt_command = decrypt_command(&filename, &key);
    Ok(Json(EnvExported { key, decrypt_command, sent_to_masked_email, variable_count, filename }))
}

fn format_dotenv(project: &str, target: EnvTarget, values: &BTreeMap<String, String>) -> String {
    let mut lines = vec![format!("# weft env export {project} --environment {target}")];
    for (name, value) in values {
        lines.push(format!("{name}={}", dotenv_value(value)));
    }
    lines.push(String::new());
    lines.join("\n")
}

fn dotenv_value(value: &str) -> String {
    let plain = value.chars().all(|c| c.is_ascii_alphanumeric() || "_-./:@%+,=?&".contains(c));
    if plain {
        return value.to_owned();
    }
    let mut quoted = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '$' => quoted.push_str("\\$"),
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    quoted
}

fn mask_email(address: &str) -> String {
    let Some((local, domain)) = address.split_once('@') else {
        return "***".into();
    };
    let first = local.chars().next().map(|c| c.to_string()).unwrap_or_else(|| "*".into());
    format!("{first}***@{domain}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_local_part() {
        assert_eq!(mask_email("ops@example.com"), "o***@example.com");
    }

    #[test]
    fn dotenv_quotes_spaces() {
        assert_eq!(dotenv_value("a b"), "\"a b\"");
        assert_eq!(dotenv_value("plain"), "plain");
    }

    #[test]
    fn export_quota_twenty_a_minute() {
        clear_export_quota();
        let now = Timestamp::from_millis(60_000);
        for _ in 0..20 {
            assert!(EXPORT_SEEN.allow(20, now));
        }
        assert!(!EXPORT_SEEN.allow(20, now));
        assert!(EXPORT_SEEN.allow(20, Timestamp::from_millis(120_000)));
    }
}
