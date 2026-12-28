//! Why the autoscaler did what it did, with the figures that decided it, for the activity log (decisions 0025, 0093).

use crate::autoscale::{
    HoldReason, Pool, PoolServer, PoolState, Scaling, ScalingPolicy, above, active_memory, has_spare,
};
use crate::autoscale_load::{Busy, busy, cpu_used};
use crate::autoscale_spread::{busy_ones, made_for_nothing, production_on, servers_of};
use crate::ids::ServerId;

#[path = "autoscale_stays.rs"]
mod why_apps_stay;
pub use why_apps_stay::stays;

/// Why `decision` was made, with the figures that decided it, for the activity log.
pub fn explain(decision: &Scaling, policy: &ScalingPolicy, pool: &Pool) -> String {
    let (reserved, total) = active_memory(pool, None);
    let share = if total == 0 { 100 } else { u128::from(reserved) * 100 / u128::from(total) };
    let load = format!("apps set aside {reserved} of {total} MB on active servers ({share}%)");
    let waiting = if pool.waiting_mb > 0 {
        format!("apps waiting for a server need {} MB; ", pool.waiting_mb)
    } else {
        String::new()
    };
    match decision {
        Scaling::ScaleOut | Scaling::Undrain(_) | Scaling::Hold(HoldReason::AtMaxServers) => {
            let high = above(reserved, total, policy.high_watermark);
            let pressure = if high { format!("{load}, above {}%", policy.high_watermark) } else { load };
            // The one a server is added for: not one that a server Weft made stands beside for nothing.
            let ones = busy_ones(policy, pool);
            let helped = ones.iter().find(|s| !made_for_nothing(policy, pool, s)).or(ones.first());
            let busy_server = helped.and_then(|s| busy(s, policy).map(|why| (*s, why)));
            let why = if pool.waiting_mb > 0 || high {
                String::new()
            } else if !has_spare(policy, pool) {
                format!("; no active server has room for another production app ({} MB)", policy.spare_mb)
            } else if let Some((server, why)) = busy_server {
                format!(
                    "; {}, and no quiet server that takes one of its apps has room for it",
                    busy_words(server, &why, policy)
                )
            } else {
                String::new()
            };
            let limit = match decision {
                Scaling::Hold(_) => format!("; at the limit of {} servers", pool.max_servers),
                _ => String::new(),
            };
            format!("{waiting}{pressure}{why}{limit}")
        }
        Scaling::Relieve { from, to, .. } | Scaling::Spread { from, to, .. } => {
            let server = pool.servers.iter().find(|s| &s.id == from);
            let why = server.and_then(|s| busy(s, policy).map(|why| busy_words(s, &why, policy)));
            format!("{}; {to} is quiet and has room for it", why.unwrap_or_else(|| format!("{from} is busy")))
        }
        Scaling::Even { from, to, .. } => {
            let share = |id: &ServerId| {
                pool.servers.iter().find(|s| &s.id == id).map_or(0, |s| {
                    u128::from(s.memory_reserved_mb) * 100 / u128::from(s.memory_total_mb).max(1)
                })
            };
            format!(
                "{from} has {}% of its memory set aside and {to} {}%: moving an app evens them out",
                share(from),
                share(to)
            )
        }
        Scaling::EndSpread { project, .. } => {
            let on = servers_of(pool, project);
            let name = on
                .first()
                .and_then(|s| production_on(s, project))
                .map_or("its production", |a| a.name.as_str());
            let ids: Vec<String> = on.iter().map(|s| s.id.to_string()).collect();
            format!(
                "{name}'s servers ({}) used no more than {}% of their processors in each of the last {} minutes, and \
                 its requests are not rising",
                listed(&ids),
                policy.low_watermark,
                policy.sustained_minutes
            )
        }
        Scaling::Drain(_) => format!("{load}, below {}%{}", policy.low_watermark, pool_cpu(policy, pool)),
        Scaling::Destroy(id) => format!("{id} is draining and runs no apps"),
        Scaling::Hold(reason) => format!("{reason:?}: {load}"),
    }
}

/// Why `server` is busy, in words.
pub fn busy_words(server: &PoolServer, why: &Busy, policy: &ScalingPolicy) -> String {
    let id = &server.id;
    let minutes = policy.sustained_minutes;
    match why {
        Busy::Cpu { percents, cpus } => {
            let shares: Vec<String> = percents.iter().map(|p| format!("{p}%")).collect();
            format!(
                "{id}'s apps used {} of its {} in the last {minutes} minutes, above {}%",
                listed(&shares),
                processors(*cpus),
                policy.high_watermark
            )
        }
        Busy::Slower { app, p95_us, before_us, requests, before } => {
            let name = server.load.apps.get(*app).map_or("an app", |a| a.name.as_str());
            format!(
                "{name} on {id} took up to {} to answer 95 in 100 requests in each of the last {minutes} minutes, \
                 against {} before, asked at least {requests} times a minute against {before}",
                took(*p95_us),
                took(*before_us)
            )
        }
        Busy::Rising { now, then, cpus } => format!(
            "{id}'s apps are asked more each minute: at the CPU each request takes now, they would use {then}% of its \
             {} in {} minutes, up from {now}%, above {}%",
            processors(*cpus),
            policy.forecast_minutes,
            policy.high_watermark
        ),
    }
}

/// "; its apps used 12% of the active servers' processors in the last 3 minutes", where every active server's CPU is
/// known.
fn pool_cpu(policy: &ScalingPolicy, pool: &Pool) -> String {
    let sustained = usize::from(policy.sustained_minutes.max(1));
    let active = pool.servers.iter().filter(|s| s.state == PoolState::Active);
    let known: Option<Vec<(u64, u64)>> = active.map(|s| cpu_used(&s.load, sustained)).collect();
    let Some((used, capacity)) = known.map(|known| {
        known
            .iter()
            .fold((0_u64, 0_u64), |(u, c), (used, cap)| (u.saturating_add(*used), c.saturating_add(*cap)))
    }) else {
        return String::new();
    };
    if capacity == 0 {
        return String::new();
    }
    let share = u128::from(used) * 100 / u128::from(capacity);
    format!(
        "; apps used {share}% of the active servers' processors in the last {} minutes",
        policy.sustained_minutes
    )
}

fn processors(cpus: u32) -> String {
    if cpus == 1 { "1 processor".to_owned() } else { format!("{cpus} processors") }
}

/// "450 ms", "1.2 s".
fn took(micros: u64) -> String {
    let ms = micros / 1_000;
    if ms < 1_000 { format!("{ms} ms") } else { format!("{}.{} s", ms / 1_000, ms % 1_000 / 100) }
}

/// "a", "a and b", "a, b and c".
pub(crate) fn listed(items: &[String]) -> String {
    match items.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
    }
}
