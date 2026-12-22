//! How a caller asks the world of `callers_world.rs` for an operation, and what is read of the world to say it did not
//! change.

use std::fmt::Debug;

use axum::http::{StatusCode, header};
use serde_json::{Map, Value, json};
use weft_contracts::Operation;
use weft_domain::TeamId;
use weft_domain::marketplace::WorkEnd;

use super::super::session_tests::{cookie, send};
use super::super::tests::{call, method};
use super::table::{Line, Row, Who, rows};
use super::world::{World, post};

/// Reads the first team is answered differently each time by itself alone: its activity log, which a secret read here is
/// written in (decision 0190), and what is made anew for whoever asks, a signed address and an install script's token.
const TOLD_ANEW: [&str; 3] = ["activity.list", "blobs.url", "servers.install_script"];

impl World {
    /// Something that happens between two rows of the table.
    pub(super) async fn meanwhile(&self, what: &str) {
        match what {
            "the team pays at Stripe" => {
                for session in self.stripe.sessions_for(&TeamId::first()) {
                    self.stripe.pay(&session.id);
                }
                let on = post(&self.app, "/v1/billing/checkout", json!({})).await;
                assert_eq!(on["on"], json!(true), "{on}");
            }
            "acme-db is backed up" => self.backed_up().await,
            "acme-db is restored" => self.work_ends(WorkEnd::Restored).await,
            other => panic!("the table says `{other}`, which nothing here does"),
        }
    }

    /// What a row says as `who` says it: each `$name` as the control plane named it, and `$new` a name no other request
    /// has, which says whose it will be.
    pub(super) fn filled(&self, who: Who, says: &Value) -> Map<String, Value> {
        self.filled.set(self.filled.get() + 1);
        let whose = if who == Who::OtherTeam { "their" } else { "acme" };
        let new = format!("{whose}-new-{}", self.filled.get());
        let fill = |text: &str| match text.strip_prefix('$') {
            Some(name) if !name.starts_with("new") => {
                self.named.get(name).unwrap_or_else(|| panic!("nothing is called `{text}`")).clone()
            }
            _ => text.replace("$new", &new),
        };
        let says = says.as_object().expect("a row says a JSON object").clone();
        says.into_iter()
            .map(|(input, value)| (input, value.as_str().map_or(value.clone(), |text| json!(fill(text)))))
            .collect()
    }

    /// `who` asks for `op`, saying `says`.
    pub(super) async fn ask(
        &self,
        who: Who,
        op: &Operation,
        says: &Map<String, Value>,
    ) -> (StatusCode, Value) {
        let (path, body) = request(op, says);
        let held = self.held.get(&who).map(String::as_str);
        match (who, held) {
            (Who::MembersBrowser | Who::RemovedMembersBrowser, Some(session)) => {
                let jar = cookie(session);
                let headers = [(header::COOKIE, jar.as_str()), (header::ORIGIN, "http://cp.weft.test")];
                let sent = send(&self.app, method(op), &path, &headers, body).await;
                (sent.status, serde_json::from_slice(&sent.body).unwrap_or(Value::Null))
            }
            _ => call(&self.app, method(op), &path, body, held).await,
        }
    }

    /// Every answer the first team's operator is given to a row that only reads: all there is to see of the team, but
    /// for what is never told the same way twice.
    pub(super) async fn as_the_first_team_reads_it(&self, table: &[Line]) -> Vec<String> {
        let mut read = Vec::new();
        let reads =
            |row: &&Row| row.op.method == weft_contracts::Method::Get && !TOLD_ANEW.contains(&row.op.id);
        for row in rows(table).filter(reads) {
            let says = self.filled(Who::Operator, &row.says);
            let mut answer = self.ask(Who::Operator, row.op, &says).await.1;
            if row.op.id == "servers.diagnose" {
                answer["activity"].take();
            }
            read.push(format!("{} {answer}", row.op.id));
        }
        read
    }

    /// The first thing `text` says that is the first team's: what it called something, or what the control plane named
    /// it.
    pub(super) fn says_the_first_teams<'t>(&self, text: &'t str) -> Option<&'t str> {
        let mut words = text.split(|c: char| !c.is_ascii_alphanumeric() && !"_-".contains(c));
        let first = TeamId::first();
        words.find(|word| {
            word.contains("acme") || *word == first.as_str() || self.named.values().any(|name| name == word)
        })
    }

    /// Everything the control plane keeps, as text: all but its log of who asked for what, where what it refused is
    /// written too (the alert addresses kept beside it are said apart), and its answers kept for a request sent twice.
    pub(super) async fn kept(&self) -> String {
        let kept = &self.state;
        let mut text = String::new();
        let stores: [&dyn Debug; 28] = [
            &kept.projects,
            &kept.deployments,
            &kept.jobs,
            &kept.servers,
            &kept.env,
            &kept.logs,
            &kept.custom_domains,
            &kept.bypass_tokens,
            &kept.accounts,
            &kept.clouds,
            &kept.storage,
            &kept.metrics,
            &kept.uptime,
            &kept.background_jobs,
            &kept.rollouts,
            &kept.disk_writes,
            &kept.billing,
            &kept.allowances,
            &kept.reports,
            &kept.uploads,
            &kept.app_states,
            &kept.networks,
            &kept.marketplace,
            &kept.share_links,
            &kept.production_keys,
            &kept.referrals,
            &kept.hygiene,
            &kept.webhooks,
        ];
        for store in stores {
            text.push_str(&format!("{store:?}\n"));
        }
        for team in [TeamId::first(), TeamId::parse("team_other").unwrap()] {
            let (named, settings) = (kept.alerts().list(&team).await, kept.alerts().settings(&team).await);
            text.push_str(&format!("{named:?} {settings:?}\n"));
        }
        text
    }
}

/// `op`'s path with what `says` fills it with, and the rest where the operation reads it: its query or its body.
fn request(op: &Operation, says: &Map<String, Value>) -> (String, Option<Value>) {
    let mut path = op.path.to_owned();
    let mut rest = Map::new();
    for (input, value) in says {
        if op.in_path(input) {
            path = path.replace(&format!("{{{input}}}"), value.as_str().expect("a path is text"));
        } else {
            rest.insert(input.clone(), value.clone());
        }
    }
    if op.uses_query() {
        let said = |(input, value): (&String, &Value)| {
            format!("{input}={}", value.as_str().map_or(value.to_string(), str::to_owned))
        };
        let query: Vec<String> = rest.iter().map(said).collect();
        return (if query.is_empty() { path } else { format!("{path}?{}", query.join("&")) }, None);
    }
    let takes_a_body = op.inputs.iter().any(|input| !op.in_path(input.name));
    (path, takes_a_body.then_some(Value::Object(rest)))
}
