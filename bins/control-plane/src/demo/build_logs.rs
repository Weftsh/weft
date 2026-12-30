//! What the builds of the demo's deployments printed, and the clock all its samples go by: one build is always under way,
//! and starts over every twenty minutes. Every other time is counted from when it last did.

use axum::extract::Query;
use axum::extract::rejection::QueryRejection;
use axum::http::Uri;
use serde::Deserialize;
use weft_contracts::{LogLineView, LogView};
use weft_domain::Timestamp;
use weft_ports::{BUILD_PROCESS, KEPT_BUILD_LINES};

use super::deployments::{Sample, Stands};
use super::names::{API, SHOP};

/// How long the build that is always under way goes on before it starts over.
const BUILDS_FOR: u64 = 20 * 60 * 1_000;
/// How often that build prints a line, and how far apart the lines of one that ended are.
const EVERY: u64 = 5_000;

const FETCHED: [&str; 6] = [
    "weft:progress step=clone",
    "weft:progress step=clone done",
    "weft:progress step=build",
    "$ npm ci",
    "added 318 packages in 8s",
    "$ npm run build",
];
const SHOP_BUILDS: [&str; 4] = [
    "> sample-shop@3.2.0 build",
    "> next build",
    "Creating an optimized production build ...",
    "Compiled successfully in 14.2s",
];
const API_BUILDS: [&str; 2] = ["> sample-api@1.8.0 build", "> tsc --project tsconfig.build.json"];
const BLOG_BUILDS: [&str; 4] =
    ["> sample-blog@2.4.0 build", "> astro build", "36 page(s) built in 4.10s", "Complete!"];
/// It ends in the reason: a variable that nobody set for previews.
const BLOG_FAILS: [&str; 4] = [
    "> sample-blog@2.5.0 build",
    "> node scripts/fetch-posts.mjs && astro build",
    "Fetching the posts ...",
    "Error: the environment variable POSTS_API_URL is not set, so there is nowhere to fetch the posts from",
];
const STARTED: [&str; 5] = [
    "weft:progress step=build done",
    "weft:progress step=health sub=Waiting on 3000",
    "weft:progress step=health done",
    "weft:progress step=cutover",
    "weft:progress step=cutover done",
];

/// The query of `deployments.logs`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Asked {
    after: Option<u64>,
    lines: Option<usize>,
}

impl Asked {
    pub(super) fn of(uri: &Uri) -> Result<Self, QueryRejection> {
        Query::try_from_uri(uri).map(|Query(asked)| asked)
    }
}

/// When the build that is under way at `now` began.
pub(super) fn began(now: Timestamp) -> Timestamp {
    Timestamp::from_millis(now.as_millis() / BUILDS_FOR * BUILDS_FOR)
}

/// Why the failed one failed, as a server reports it: the command, how it ended and what it printed.
pub(super) fn failure() -> String {
    format!("`npm run build` exited with 1:\n{}", BLOG_FAILS.join("\n"))
}

/// What `asked` reads of `deployment`'s build log: with no `after` the newest lines, else those that came next.
pub(super) fn read(deployment: &Sample, asked: &Asked, now: Timestamp) -> LogView {
    let mut lines = printed(deployment, now);
    let limit = asked.lines.unwrap_or(KEPT_BUILD_LINES).clamp(1, KEPT_BUILD_LINES);
    if let Some(after) = asked.after {
        lines.retain(|line| line.seq > after);
        lines.truncate(limit);
    } else {
        lines.drain(..lines.len().saturating_sub(limit));
    }
    let next = lines.last().map_or(asked.after.unwrap_or(0), |line| line.seq);
    LogView { lines, next }
}

/// All that `deployment`'s build has printed by `now`.
fn printed(deployment: &Sample, now: Timestamp) -> Vec<LogLineView> {
    let from = deployment.made_at(now).as_millis();
    let building = deployment.stands == Stands::Building;
    let texts = if building { so_far(now) } else { whole(deployment) };
    // The line's place goes by the time where the build starts over, so a reader who follows it is never sent back.
    let before = if building { from / EVERY } else { 0 };
    let line = |(nth, text): (u64, String)| LogLineView {
        seq: before + nth + 1,
        revision: deployment.id.to_owned(),
        process: BUILD_PROCESS.to_owned(),
        at: from + nth * EVERY,
        text,
    };
    (0..).zip(texts).map(line).collect()
}

/// The log of a build that ended.
fn whole(deployment: &Sample) -> Vec<String> {
    let (builds, then): (&[&str], &[&str]) = match deployment.project {
        _ if deployment.stands == Stands::Failed => (&BLOG_FAILS, &[]),
        project if project == SHOP.name => (&SHOP_BUILDS, &STARTED),
        project if project == API.name => (&API_BUILDS, &STARTED),
        _ => (&BLOG_BUILDS, &STARTED),
    };
    [&FETCHED, builds, then].concat().into_iter().map(str::to_owned).collect()
}

/// What the build under way has printed by `now`: its steps, then a line for each page until it starts over.
fn so_far(now: Timestamp) -> Vec<String> {
    let steps = FETCHED.into_iter().chain(SHOP_BUILDS).map(str::to_owned);
    let pages = BUILDS_FOR / EVERY - (FETCHED.len() + SHOP_BUILDS.len()) as u64;
    let made = (1..=pages).map(|page| format!("Generating static pages ({page}/{pages})"));
    let until = now.since(began(now)).as_millis() / u128::from(EVERY);
    (0..=until).zip(steps.chain(made)).map(|(_, text)| text).collect()
}
