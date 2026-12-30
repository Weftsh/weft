//! Every operation the contract offers, asked by every kind of caller there is, each answer held to a table written by
//! hand (`callers.txt`). `env.set`, `env.copy_from` and `env.export` each once had a guard that did not match what the
//! operation did for one kind of caller, which a test of one operation or one guard does not see: this walks them all.

#[path = "callers_asking.rs"]
mod asking;
#[path = "callers_session_tests.rs"]
mod session;
#[path = "callers_table.rs"]
mod table;
#[path = "team_named_tests.rs"]
mod team_named;
#[path = "callers_world.rs"]
mod world;

use std::collections::BTreeSet;

use axum::http::StatusCode;
use serde_json::{Map, Value};
use weft_contracts::{Method, OPERATIONS};
use weft_domain::marketplace::{TemplateStatus, catalog_entries};

use self::table::{Answer, Line, Row, Theirs, Who, rows, table};
use self::world::{World, world};

/// The walk itself: the world, the rows it reads the first team by, and every answer that was not the table's.
struct Walk {
    world: World,
    wrong: Vec<String>,
}

#[tokio::test]
async fn answers_each_kind_of_caller_as_the_table_says_and_changes_nothing_for_whoever_it_refuses() {
    let table = table();
    let mut walk = Walk { world: world().await, wrong: Vec::new() };
    for line in &table {
        match line {
            Line::Row(row) => {
                walk.refuses(row).await;
                walk.answers_the_other_team(row, &table).await;
                walk.answers_who_may(row).await;
            }
            Line::Meanwhile(happens) => walk.world.meanwhile(happens).await,
        }
    }
    assert!(walk.wrong.is_empty(), "{} answers are wrong:\n{}", walk.wrong.len(), walk.wrong.join("\n"));
}

impl Walk {
    /// Asks as everyone who may not.
    async fn refuses(&mut self, row: &Row) {
        let before = self.world.kept().await;
        for who in Who::ALL.into_iter().filter(|who| *who != Who::OtherTeam && !row.may.contains(who)) {
            self.ask(who, row, &Answer::refused_to(who)).await;
        }
        self.unchanged_since(&before, row, "someone it refuses").await;
    }

    /// Asks as a member of the other team: about their own, they are told nothing of the first team's, which stays as
    /// it was; about the first team's, they find nothing, and nothing changes.
    async fn answers_the_other_team(&mut self, row: &Row, table: &[Line]) {
        let own = match &row.theirs {
            Theirs::Nothing(answer) => {
                let before = self.world.kept().await;
                self.ask(Who::OtherTeam, row, answer).await;
                return self.unchanged_since(&before, row, "the other team").await;
            }
            Theirs::Own(answer) => answer,
        };
        let changes = row.op.method != Method::Get;
        let before = if changes { self.world.as_the_first_team_reads_it(table).await } else { Vec::new() };
        let (said, answer) = self.ask(Who::OtherTeam, row, own).await;
        let mut text = answer.to_string();
        for value in said.values().filter_map(Value::as_str).filter(|value| !value.is_empty()) {
            text = text.replace(value, "");
        }
        if let Some(theirs) = self.world.says_the_first_teams(&text) {
            self.wrong.push(format!("{}: tells the other team of `{theirs}`: {answer}", row.op.id));
        }
        if changes {
            let after = self.world.as_the_first_team_reads_it(table).await;
            for (was, is) in before.iter().zip(&after).filter(|(was, is)| was != is) {
                let id = row.op.id;
                self.wrong
                    .push(format!("{id}: asked by the other team, the first's went from {was} to {is}"));
            }
        }
    }

    /// Asks as everyone who may, the first of them the control: that the request everyone else was refused is a good
    /// one. What is answered that it did nothing did nothing.
    async fn answers_who_may(&mut self, row: &Row) {
        for (nth, who) in row.may.iter().enumerate() {
            let answer = if nth == 0 { &row.first } else { &row.then };
            let before = if answer.is_done() { None } else { Some(self.world.kept().await) };
            self.ask(*who, row, answer).await;
            if let Some(before) = before {
                self.unchanged_since(&before, row, "whoever is told nothing was done").await;
            }
        }
    }

    /// Asks once, and holds the answer to `expected`: what was said, and what was answered.
    async fn ask(&mut self, who: Who, row: &Row, expected: &Answer) -> (Map<String, Value>, Value) {
        let said = self.world.filled(who, &row.says);
        let (status, answer): (StatusCode, Value) = self.world.ask(who, row.op, &said).await;
        if !expected.is(status, &answer) {
            let (id, says) = (row.op.id, &row.says);
            self.wrong.push(format!("{id} {says} as {who:?}: {status} {answer}, not {expected}"));
        }
        (said, answer)
    }

    async fn unchanged_since(&mut self, before: &str, row: &Row, whom: &str) {
        let after = self.world.kept().await;
        for (was, is) in before.lines().zip(after.lines()).filter(|(was, is)| was != is) {
            let same = was.bytes().zip(is.bytes()).take_while(|(a, b)| a == b).count();
            let near = |text: &str| text.chars().skip(same.saturating_sub(60)).take(200).collect::<String>();
            let (id, says) = (row.op.id, &row.says);
            let (was, is) = (near(was), near(is));
            self.wrong.push(format!("{id} {says}: asked by {whom}, it changed `{was}` to `{is}`"));
        }
    }
}

#[test]
fn every_operation_has_a_row_that_says_who_may_ask_for_it() {
    let table = table();
    let listed: BTreeSet<&str> = rows(&table).map(|row| row.op.id).collect();
    let offered: BTreeSet<&str> = OPERATIONS.iter().map(|op| op.id).collect();
    let missing: Vec<_> = offered.difference(&listed).collect();
    assert!(missing.is_empty(), "say in callers.txt who may ask for {missing:?}, and what each is answered");
    let done: BTreeSet<&str> = rows(&table).filter(|row| row.first.is_done()).map(|row| row.op.id).collect();
    let can_be_made = catalog_entries().iter().any(|entry| entry.status == TemplateStatus::Available);
    let mut never: Vec<_> = offered.difference(&done).collect();
    never.retain(|id| can_be_made || **id != "marketplace.provision");
    assert!(never.is_empty(), "no row shows {never:?} done for whoever may, so its refusals prove nothing");
}

/// The inputs that name the project, network or service an operation is on.
const NAMES_WHOSE: [&str; 3] = ["name", "network", "service"];

/// The inputs that name a thing it has, or another it acts with.
const NAMES_A_THING: [&str; 8] =
    ["id", "from", "project", "deployment", "upload", "domain", "backup", "server"];

/// The inputs that name nothing another project could have by that name. A new input goes in one list or another.
const SAYS_SOMETHING: &str = "
    access_key access_key_id address after attempts auto_deploy branch branch_previews_enabled
    bucket build_command bytes cloud command commit days delay dev_command dockerfile_path
    downtime_alert_delay_seconds dry_run enabled endpoint environment environments event events
    expires freeze_previews freeze_production host install_command keep_key key keys labels leave_servers lines login
    max_servers memory_previews memory_production minutes mode no_redeploy node_version only output_directory overwrite own_bucket password
    path
    pause_alerts_during_deploy payload per port prefix private production_branch promo_code protect
    provider range reach reason region repo report requests root_directory schedule scope secret
    secret_access_key sha256 size state template token uptime_alerts_enabled uptime_recovery_alerts
    url user value vercel_project vercel_team vercel_token weft_logs who without_backup worker_only";

#[test]
fn an_operation_that_names_a_second_thing_has_a_row_where_it_is_anothers() {
    let table = table();
    for op in OPERATIONS {
        for input in op.inputs {
            let named = input.name;
            let known = NAMES_WHOSE.contains(&named) || NAMES_A_THING.contains(&named);
            let known = known || SAYS_SOMETHING.split_whitespace().any(|said| said == named);
            assert!(known, "does `{named}`, which {} takes, name a thing? Say so here", op.id);
        }
        let Some(whose) = NAMES_WHOSE.into_iter().find(|input| op.in_path(input)) else {
            continue;
        };
        for input in op.inputs.iter().filter(|input| NAMES_A_THING.contains(&input.name)) {
            let anothers = |row: &Row| {
                let said = |input: &str| row.says[input].as_str().unwrap_or_default();
                said(whose).starts_with("their-")
                    || (said(whose) == "acme-shop" && said(input.name).contains("blog"))
            };
            let rows = rows(&table).filter(|row| row.op.id == op.id).any(anothers);
            assert!(rows, "no row asks {} for a `{}` that is another project's or team's", op.id, input.name);
        }
    }
}
