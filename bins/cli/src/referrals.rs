//! `weft referrals` and `weft referrals copied` (decision 0198).

use clap::{Args, Subcommand};
use weft_contracts::{ApiError, ReferralView};

use crate::Done;
use crate::client::Client;

/// `weft referrals`: shows this member's referral link and counts; `copied` records a copy.
#[derive(Debug, Args)]
pub struct ReferralsArgs {
    #[command(subcommand)]
    pub command: Option<ReferralsCommand>,
}

#[derive(Debug, Subcommand)]
pub enum ReferralsCommand {
    /// Record that this member copied their referral link
    Copied,
}

/// What `weft referrals` answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReferralsDone(pub ReferralView);

pub(crate) fn execute(client: &Client, command: Option<&ReferralsCommand>) -> Result<Done, ApiError> {
    let view = match command {
        None => client.get("/v1/referrals")?,
        Some(ReferralsCommand::Copied) => client.post("/v1/referrals/copied", &serde_json::json!({}))?,
    };
    Ok(Done::Referrals(ReferralsDone(view)))
}

pub(crate) fn json(done: &ReferralsDone) -> serde_json::Result<String> {
    serde_json::to_string_pretty(&done.0)
}

pub(crate) fn text(done: &ReferralsDone) -> String {
    let view = &done.0;
    format!(
        "Link: {}\nCode: {}\n{} signed up\n{} paid\n{} free months",
        view.link, view.code, view.signed_up, view.converted, view.free_months
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prints_the_link_and_counts() {
        let done = ReferralsDone(ReferralView {
            code: "abcdefghjk".into(),
            link: "https://weft.sh/r/abcdefghjk".into(),
            signed_up: 2,
            converted: 1,
            free_months: 1,
        });
        assert_eq!(
            text(&done),
            "Link: https://weft.sh/r/abcdefghjk\nCode: abcdefghjk\n2 signed up\n1 paid\n1 free months"
        );
    }
}
