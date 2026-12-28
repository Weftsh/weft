//! Why a team's apps stay where they are while its account is at the limit and one of its servers is nearly empty, and
//! what the team can do about it (decision 0254): the sentences of `clouds.list`, the activity log and the mail.
//!
//! They are about the emptiest server and the apps on each server far enough from it, and what keeps each app is what
//! the rule itself asks (`crate::autoscale_even::kept_by`), so they never say other than what Weft does.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use crate::autoscale::{Pool, PoolServer, ScalingPolicy};
use crate::autoscale_even::{KeptBy, evening_out, far_apart, kept_by, small_enough};
use crate::autoscale_load::{AppLoad, PassedOver};
use crate::cloud::CloudKind;
use crate::env::EnvTarget;
use drain::{InTheWay, in_the_way};

#[path = "autoscale_stays/drain.rs"]
mod drain;

/// The most reasons said: those that hold the most memory.
const MOST: usize = 3;

/// Why nothing moves to the emptiest server of an account at its limit: what it has unused, then each reason once. Empty
/// where no two servers are far apart, where an app may go, and while a move of the team is on its way. `not_on` is the
/// account that would have to scale for anything to move, where its autoscaling is off or a dry run: that is said alone.
pub fn stays(policy: &ScalingPolicy, pool: &Pool, not_on: Option<CloudKind>) -> Vec<String> {
    let apart = far_apart(policy, pool).filter(|_| pool.under_way.is_empty());
    let Some((emptiest, fuller)) = apart else { return Vec::new() };
    if let Some(kind) = not_on {
        let kind = kind.as_str();
        return vec![format!(
            "Autoscaling is not on in {kind}, so Weft moves nothing. `weft clouds scaling {kind} on` lets it."
        )];
    }
    if evening_out(policy, pool).is_some() {
        return Vec::new();
    }
    let set_aside =
        u128::from(emptiest.memory_reserved_mb) * 100 / u128::from(emptiest.memory_total_mb.max(1));
    let free = 100_u128.saturating_sub(set_aside);
    let unused = format!("{} has {free}% of its memory free, and nothing can move there.", emptiest.id);
    let mut held: Vec<(Reason, Held<'_>)> = reasons(policy, pool, emptiest, &fuller).into_iter().collect();
    held.sort_by_key(|(reason, held)| (Reverse(held.memory_mb), *reason));
    let said = held.iter().take(MOST).map(|(reason, held)| reason.words(held, emptiest, pool));
    std::iter::once(unused).chain(said).collect()
}

/// A reason with words, in the order they come in where two hold as much memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Reason {
    Domain,
    NoProductions,
    NoPreviews,
    NoApps,
    Folder,
    Memory,
    Moved,
    Processors,
    Size,
    AtWork,
    Cancelled,
}

/// What a reason holds back: how much memory its apps set aside, and the app that sets aside the most, with its server.
struct Held<'a> {
    memory_mb: u64,
    from: &'a PoolServer,
    app: &'a AppLoad,
}

fn reasons<'a>(
    policy: &ScalingPolicy,
    pool: &Pool,
    to: &PoolServer,
    fuller: &[&'a PoolServer],
) -> BTreeMap<Reason, Held<'a>> {
    let mut all: BTreeMap<Reason, Held<'a>> = BTreeMap::new();
    for from in fuller {
        // "No app there is small enough" is said only where that is so, whatever else keeps the small ones.
        let mut apps = from.load.apps.iter().filter(|app| app.memory_mb > 0 && !app.spread);
        let one_fits = apps.any(|app| small_enough(policy, pool, (from, to), app));
        for app in &from.load.apps {
            let reason = kept_by(policy, pool, (from, to), app).and_then(|by| Reason::of(by, to, app));
            let Some(reason) = reason.filter(|r| *r != Reason::Size || !one_fits) else { continue };
            let held = all.entry(reason).or_insert(Held { memory_mb: 0, from, app });
            held.memory_mb = held.memory_mb.saturating_add(app.memory_mb);
            let rank = |a: &'a AppLoad| (Reverse(a.memory_mb), &a.project, a.environment);
            if rank(app) < rank(held.app) {
                (held.from, held.app) = (from, app);
            }
        }
    }
    all
}

impl Reason {
    fn of(by: KeptBy, to: &PoolServer, app: &AppLoad) -> Option<Self> {
        Some(match by {
            KeptBy::Itself => return None,
            KeptBy::Domain => Self::Domain,
            KeptBy::Labels if !to.takes(EnvTarget::Production) && !to.takes(EnvTarget::Preview) => {
                Self::NoApps
            }
            KeptBy::Labels if app.environment == EnvTarget::Production => Self::NoProductions,
            KeptBy::Labels => Self::NoPreviews,
            KeptBy::Processors => Self::Processors,
            KeptBy::Size => Self::Size,
            KeptBy::AtWork => Self::AtWork,
            KeptBy::PassedOver(PassedOver::Folder) => Self::Folder,
            KeptBy::PassedOver(PassedOver::WaitsForMemory) => Self::Memory,
            KeptBy::PassedOver(PassedOver::Cancelled) => Self::Cancelled,
            KeptBy::PassedOver(PassedOver::Moved) | KeptBy::Moving => Self::Moved,
        })
    }

    fn words(self, Held { from, app, .. }: &Held<'_>, to: &PoolServer, pool: &Pool) -> String {
        let drained = || drained(pool, from);
        let (name, from, labels) = (&app.name, &from.id, all_apps(to));
        let to = &to.id;
        match self {
            Self::Domain => {
                let domain = app.pinned_by.as_deref().unwrap_or("a custom domain");
                format!(
                    "{name} stays on {from}, because {domain} points at that server's address{}",
                    drained()
                )
            }
            Self::NoProductions => format!(
                "{to} takes only previews. `weft servers label {to} {labels}` lets production go there too."
            ),
            Self::NoPreviews => format!(
                "{to} takes only production. `weft servers label {to} {labels}` lets previews go there too."
            ),
            Self::NoApps => {
                format!("{to} only builds. `weft servers label {to} {labels}` lets apps go there too.")
            }
            Self::Folder if app.environment == EnvTarget::Production => format!(
                "{name} was deployed from a folder, so only {from} has its build. Deploy it from its repository, and \
                 it can move."
            ),
            Self::Folder => format!(
                "{name} were deployed from a folder, so only {from} has their build. Deploy them from their \
                 repository, and they can move."
            ),
            Self::Memory if app.environment == EnvTarget::Production => {
                format!(
                    "{name} stays on {from}, because its next deploy waits for more memory than {from} has for it."
                )
            }
            Self::Memory => {
                format!(
                    "{name} stay on {from}, because their next deploy waits for more memory than {from} has for them."
                )
            }
            Self::Moved => {
                "The apps that could go moved in the last 24 hours. Weft moves an app to even servers \
                            out once a day at most."
                    .to_owned()
            }
            Self::Processors => format!(
                "{to} has another kind of processor than {from}, so builds from there do not run on it."
            ),
            Self::Size => format!("No app on {from} is small enough to make the two more even."),
            Self::AtWork => {
                format!("{to}'s processors are at work, so no app moves there until they are quiet.")
            }
            Self::Cancelled => {
                "A move of an app that could go was cancelled in the last 24 hours. Weft may try it \
                                again after that."
                    .to_owned()
            }
        }
    }
}

/// How a sentence about an app that only a drain of `from` moves ends: with the command where that empties the server,
/// and else with what is in its way, as a drain that is refused or stops halfway helps nobody.
fn drained(pool: &Pool, from: &PoolServer) -> String {
    let id = &from.id;
    match in_the_way(pool, from) {
        None => format!(". `weft servers drain {id}` moves it, and says which record to change."),
        Some(InTheWay::Labels(EnvTarget::Production)) => {
            ", and no other server takes productions.".to_owned()
        }
        Some(InTheWay::Labels(EnvTarget::Preview)) => ", and no other server takes previews.".to_owned(),
        Some(InTheWay::Room) => format!(", and no other server has room for everything on {id}."),
        Some(InTheWay::Processors(to)) => {
            format!(", and a drain would take apps to {to}, which has another kind of processor.")
        }
        Some(InTheWay::Folder(AppLoad { name, environment: EnvTarget::Production, .. })) => {
            format!(", and {name} was deployed from a folder, so only {id} has its build.")
        }
        Some(InTheWay::Folder(AppLoad { name, .. })) => {
            format!(", and {name} were deployed from a folder, so only {id} has their build.")
        }
    }
}

/// The labels `to` has, with those it lacks to take every app.
fn all_apps(to: &PoolServer) -> String {
    let others = to.labels.iter().map(|label| label.as_str()).filter(|l| !["prod", "preview"].contains(l));
    ["prod", "preview"].into_iter().chain(others).collect::<Vec<_>>().join(",")
}

#[cfg(test)]
#[path = "autoscale_stays_tests.rs"]
mod tests;
