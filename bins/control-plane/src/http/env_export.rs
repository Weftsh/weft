//! Split-channel encrypted `.env` export (decision 0200): email ciphertext to an address confirmed long enough ago,
//! HTTP returns only the one-time key.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use weft_adapter_crypto::{
    decrypt_command, encode_blob_base64, encrypt_aes256_cbc_pbkdf2, one_time_passphrase,
};
use weft_contracts::{EnvExported, ErrorCode, ExportEnv};
use weft_domain::alerts::{NoExportAddress, export_address};
use weft_domain::allowance::wait_words;
use weft_domain::{EnvTarget, Mail, SESSION_LENGTH, dotenv_line};
use weft_ports::Mailer;

use super::Team;
use super::failure::Failure;
use crate::quotas::Quota;
use crate::state::{AppState, Stores};

/// Mails with an export (decision 0200): twenty a minute from each team, so one team's exports are never another's, and
/// no more than ten teams' worth from the control plane, whose relay they all go through.
const EXPORTS: Quota = Quota { what: "env.export", each: 20, together: 200 };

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

    let Some(mailer) = state.mailer.as_ref() else {
        return Err(Failure::new(
            ErrorCode::Unavailable,
            "email is not configured on this control plane: set the SMTP relay to export encrypted variables",
        ));
    };

    let addresses =
        state.alerts().list(&team).await.map_err(|e| Failure::new(ErrorCode::Unavailable, e.to_string()))?;
    let to = export_address(&addresses, state.clock.now()).map_err(|why| refused(why, &name, target))?;

    let values = state.env_vars().values_for_build(&project.id, target).await?;
    // Once nothing but the relay can refuse it.
    if let Err(wait) = state.counted.quotas.take(&EXPORTS, team.as_str(), state.clock.now()) {
        return Err(Failure::new(
            ErrorCode::RateLimited,
            format!(
                "export is limited to twenty a minute for each team: try again in {} s",
                wait.as_secs() + 1
            ),
        ));
    }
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
        to: to.clone(),
        subject: format!("Weft encrypted env: {filename}"),
        text: format!(
            "Encrypted environment variables for project {project_name} ({target}).\n\n\
             Save the block below as {filename}, then decrypt with the one-time key shown once in the dashboard \
             or CLI (that key was never emailed).\n\n\
             -----BEGIN WEFT ENV ENC-----\n{b64}\n-----END WEFT ENV ENC-----\n"
        ),
    };
    // Counted above (decision 0200), and to an address that agreed.
    // ast-grep-ignore: mail-sent-uncounted
    Mailer::send(mailer.as_ref(), &mail)
        .await
        .map_err(|e| Failure::new(ErrorCode::Unavailable, e.to_string()))?;

    let sent_to_masked_email = mask_email(to.as_str());
    let decrypt_command = decrypt_command(&filename, &key);
    Ok(Json(EnvExported { key, decrypt_command, sent_to_masked_email, variable_count, filename }))
}

/// Why the export has nowhere to go, and what to do meanwhile. The address is masked, as in the answer: an agent's
/// token may export, and may not list the team's addresses.
fn refused(why: NoExportAddress, project: &str, target: EnvTarget) -> Failure {
    let why = match why {
        NoExportAddress::NoneConfirmed => {
            "add and confirm a team alert address first (`weft alerts add`): export emails the encrypted file there"
                .to_owned()
        }
        NoExportAddress::TooNew { first, wait } => format!(
            "an export is mailed only to a team alert address confirmed at least {} hours ago: {} can be used {}. \
             `weft env pull {project} --environment {target}` reads the variables now, with a token",
            SESSION_LENGTH.as_secs() / 3600,
            mask_email(first.as_str()),
            wait_words(wait),
        ),
    };
    Failure::new(ErrorCode::InvalidInput, why)
}

fn format_dotenv(project: &str, target: EnvTarget, values: &BTreeMap<String, String>) -> String {
    let mut lines = vec![format!("# weft env export {project} --environment {target}")];
    for (name, value) in values {
        lines.push(dotenv_line(name, value));
    }
    lines.push(String::new());
    lines.join("\n")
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
        let values = [("A", "a b"), ("B", "plain")].map(|(name, value)| (name.to_owned(), value.to_owned()));
        let dotenv = format_dotenv("shop", EnvTarget::Preview, &values.into());
        assert_eq!(dotenv, "# weft env export shop --environment preview\nA=\"a b\"\nB=plain\n");
    }
}
