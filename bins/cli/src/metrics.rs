//! `weft metrics` for people: the window's totals on one line, the fullest instance where one was measured, then a
//! line per minute (UTC). `--json` gives
//! the minutes as the API answers them.

use weft_contracts::{FullestView, MetricsView, MinuteView};
use weft_domain::MinuteTotals;
use weft_ports::KEPT_METRIC_MINUTES;

pub(crate) fn text(project: &str, minutes: u64, view: &MetricsView) -> String {
    let minutes = minutes.clamp(1, KEPT_METRIC_MINUTES);
    let window =
        if minutes == 1 { "the last minute".to_owned() } else { format!("the last {minutes} minutes") };
    if view.minutes.is_empty() {
        return format!(
            "Nothing counted for {project} in {window}: its router counts requests from the \
             first one it answers, and its server sends them within seconds."
        );
    }
    let all = view.minutes.iter().fold(MinuteTotals::default(), |sum, m| sum.plus(m.totals));
    let mut lines = vec![format!(
        "{project}, {window}: {} ({} 2xx, {} 3xx, {} 4xx, {} 5xx), {} sent",
        if all.requests == 1 { "1 request".to_owned() } else { format!("{} requests", all.requests) },
        all.ok,
        all.redirects,
        all.client_errors,
        all.server_errors,
        bytes(all.bytes_out)
    )];
    lines.extend(fullest(view));
    lines.extend([
        String::new(),
        format!(
            "{:<5}  {:>8}  {:>5}  {:>5}  {:>8}  {:>8}  {:>8}  {:>8}  {:>6}",
            "UTC", "REQUESTS", "4XX", "5XX", "P50", "P95", "SENT", "CPU", "MEMORY"
        ),
    ]);
    lines.extend(view.minutes.iter().map(row));
    lines.join("\n")
}

/// `Fullest instance: production 84 of 512 MB, previews 61 of 256 MB`: those that were measured, or nothing.
fn fullest(view: &MetricsView) -> Option<String> {
    let of = |name: &str, found: Option<FullestView>| {
        found.map(|held| format!("{name} {} of {} MB", held.used_mb, held.limit_mb))
    };
    let measured = [of("production", view.fullest_production), of("previews", view.fullest_previews)];
    let measured: Vec<String> = measured.into_iter().flatten().collect();
    (!measured.is_empty()).then(|| format!("Fullest instance: {}", measured.join(", ")))
}

fn row(minute: &MinuteView) -> String {
    let t = &minute.totals;
    let of_day = minute.at / 60_000 % 1_440;
    format!(
        "{:02}:{:02}  {:>8}  {:>5}  {:>5}  {:>8}  {:>8}  {:>8}  {:>8}  {:>6}",
        of_day / 60,
        of_day % 60,
        t.requests,
        t.client_errors,
        t.server_errors,
        latency(t.p50_us, t.requests),
        latency(t.p95_us, t.requests),
        bytes(t.bytes_out),
        t.cpu_ms.map_or_else(|| "-".to_owned(), |ms| latency(ms.saturating_mul(1_000), 1)),
        t.memory_mb.map_or_else(|| "-".to_owned(), |mb| format!("{mb} MB")),
    )
}

/// `850 µs`, `12 ms`, `1.4 s`; `-` for a minute with no requests.
pub(crate) fn latency(micros: u64, requests: u64) -> String {
    match micros {
        _ if requests == 0 => "-".to_owned(),
        0..1_000 => format!("{micros} µs"),
        1_000..10_000 => format!("{}.{} ms", micros / 1_000, micros / 100 % 10),
        10_000..1_000_000 => format!("{} ms", micros / 1_000),
        _ => format!("{}.{} s", micros / 1_000_000, micros / 100_000 % 10),
    }
}

/// `512 B`, `3.4 KB`, `12 MB`, in powers of 1024.
pub(crate) fn bytes(n: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if n < 1_024 {
        return format!("{n} B");
    }
    let mut value = n;
    let mut unit = 0;
    while value >= 1_024 * 1_024 && unit + 1 < UNITS.len() {
        value /= 1_024;
        unit += 1;
    }
    let name = UNITS.get(unit).copied().unwrap_or("TB");
    if value < 10 * 1_024 {
        format!("{}.{} {name}", value / 1_024, value % 1_024 * 10 / 1_024)
    } else {
        format!("{} {name}", value / 1_024)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minute(at: u64, requests: u64, client_errors: u64) -> MinuteView {
        let totals = MinuteTotals {
            requests,
            ok: requests - client_errors,
            client_errors,
            p50_us: 850,
            p95_us: 12_400,
            bytes_out: 3_500,
            memory_mb: Some(42),
            ..MinuteTotals::default()
        };
        MinuteView { at, totals }
    }

    fn view(minutes: Vec<MinuteView>) -> MetricsView {
        MetricsView { minutes, fullest_production: None, fullest_previews: None }
    }

    #[test]
    fn says_the_windows_totals_then_each_minute_in_utc() {
        let view = view(vec![minute(14 * 3_600_000, 4, 1), minute(14 * 3_600_000 + 60_000, 2, 0)]);
        let text = text("shop", 60, &view);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines[0],
            "shop, the last 60 minutes: 6 requests (5 2xx, 0 3xx, 1 4xx, 0 5xx), 6.8 KB sent"
        );
        assert!(
            lines[3]
                .starts_with("14:00         4      1      0    850 µs     12 ms    3.4 KB         -   42 MB"),
            "{}",
            lines[3]
        );
        assert!(lines[4].starts_with("14:01"), "{}", lines[4]);
    }

    #[test]
    fn says_the_fullest_instance_under_the_totals_naming_only_what_was_measured() {
        let of = |used_mb, limit_mb| Some(FullestView { used_mb, limit_mb, at: 0 });
        let second = |fullest_production, fullest_previews| {
            let view = MetricsView { fullest_production, fullest_previews, ..view(vec![minute(0, 1, 0)]) };
            text("shop", 60, &view).lines().nth(1).unwrap().to_owned()
        };
        let (production, previews) = (of(84, 512), of(61, 256));
        assert_eq!(
            second(production, previews),
            "Fullest instance: production 84 of 512 MB, previews 61 of 256 MB"
        );
        assert_eq!(second(production, None), "Fullest instance: production 84 of 512 MB");
        assert_eq!(second(None, previews), "Fullest instance: previews 61 of 256 MB");
        assert_eq!(second(None, None), "", "no such line");
    }

    #[test]
    fn says_the_last_minute_as_one() {
        let text = text("shop", 1, &view(vec![minute(0, 1, 0)]));
        assert!(text.starts_with("shop, the last minute: 1 request (1 2xx"), "{text}");
    }

    #[test]
    fn says_so_when_nothing_was_counted() {
        let text = text("blog", 100_000, &view(Vec::new()));
        assert!(text.starts_with("Nothing counted for blog in the last 1440 minutes"), "{text}");
    }

    #[test]
    fn reads_sizes_and_times_at_a_glance() {
        assert_eq!(
            [bytes(512), bytes(1_536), bytes(20 * 1_024), bytes(5 * 1_024 * 1_024)],
            ["512 B", "1.5 KB", "20 KB", "5.0 MB"]
        );
        assert_eq!(
            [latency(999, 1), latency(1_250, 1), latency(48_000, 1), latency(2_300_000, 1), latency(5, 0)],
            ["999 µs", "1.2 ms", "48 ms", "2.3 s", "-"]
        );
    }
}
