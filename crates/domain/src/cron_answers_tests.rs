//! The cron page of weft.sh reads a schedule in TypeScript (`web/site/src/tools/cron-healthcheck/cron.ts`). This writes
//! what [`CronSchedule`] answers for a few hundred of them to `cron_answers.json`, and the page's own test holds the page
//! to every line: what one takes, refuses or runs, so does the other.

use std::collections::BTreeSet;

use super::*;

/// 2026-12-22 14:30:20 in UTC, a Tuesday.
const AFTER: Timestamp = Timestamp::from_millis(1_797_949_820_000);
/// How many runs are written of each.
const RUNS: usize = 5;
/// How many days are looked through for them: as many as the page looks through (`FURTHEST`).
const DAYS: u64 = 366 * 9;
const MINUTE: u64 = 60_000;
const DAY: u64 = 1_440 * MINUTE;

/// What somebody thought of: each is here for a reason of its own.
const THOUGHT_OF: [&str; 77] = [
    "* * * * *",
    "0 8 * * *",
    "0 3 * * *",
    "*/15 * * * *",
    "0 9-17/4 * * 1-5",
    "30 6,18 1,15 * *",
    // From 5 to the end, every 20.
    "5/20 14 * * *",
    // One minute after the moment, and the minute it falls in.
    "31 14 * * *",
    "30 14 * * *",
    // Sunday is 0, and 7.
    "0 0 * * 0",
    "0 0 * * 7",
    "0 0 * * 5-7",
    "0 0 * * 0-7",
    "0 0 * * 7/2",
    // Both day fields name days: either will do. Every date by its number is still a restriction, and `*/1` is none.
    "0 0 13 * 5",
    "0 0 24 * 5",
    "0 0 1-31 * 5",
    "0 0 */1 * 5",
    "0 0 1/1 * 5",
    "0 0 */2 * 5",
    "0 0 *,3 * 5",
    "0 0 13 * 0-6",
    "0 0 13 * */1",
    "0 0 13 * *,2",
    // Leap days, month ends, and days no month has.
    "0 12 29 2 *",
    "59 23 31 12 *",
    "0 0 1 1 *",
    "0 0 31 * *",
    "0 0 30 2 *",
    "* * 31 2,4,6 *",
    // Not five fields.
    "",
    " ",
    "daily",
    "0 0 * *",
    "* * * *",
    "* * * * * *",
    // Outside a field, or nothing to move by.
    "61 * * * *",
    "* 24 * * *",
    "0 25 * * *",
    "0 0 0 * *",
    "0 0 * 13 *",
    "0 0 * * 8",
    "5-1 * * * *",
    "*/0 * * * *",
    "61/0 * * * *",
    // The first field that is wrong is the one named.
    "61 25 0 13 8",
    // Names, and what other crons know.
    "0 0 * * MON",
    "0 9 * * MON-FRI",
    "0 0 * JAN *",
    "0 0 L * *",
    "0 0 ? * *",
    "@daily",
    // Numbers written another way, and parts left out or said twice.
    "007 03 * * *",
    "1,,2 * * * *",
    "1, * * * *",
    "1- * * * *",
    "-1 * * * *",
    "1/ * * * *",
    "/5 * * * *",
    "+1 * * * *",
    "1.5 * * * *",
    "1e1 * * * *",
    "0x5 * * * *",
    "\u{663} * * * *",
    "1-2-3 * * * *",
    "1/2/3 * * * *",
    "*-5 * * * *",
    "** * * * *",
    // Steps from the range's start, and at the largest a number can be.
    "53/1 * * * *",
    "7/4294967295 * * * *",
    "*/4294967295 * * * *",
    "*/4294967296 * * * *",
    "0-4294967296 * * * *",
    "99999999999999999999999999 * * * *",
    // What stands between two fields: any white space, and a byte order mark is none.
    "  0\t3 \n*  * * ",
    "0\u{a0}3\u{85}*\u{2003}* *",
    "\u{feff}0 3 * * *",
];

/// Numbers that look picked at random and are the same in every run (Knuth's MMIX generator).
struct Picks(u64);

impl Picks {
    /// One of `low..=high`.
    fn number(&mut self, low: u32, high: u32) -> u32 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        low + u32::try_from((self.0 >> 33) % u64::from(high - low + 1)).unwrap()
    }

    /// A field of the `kind`th of eight: `*`, a number, a range or a list, with a step from the fifth on.
    fn field(&mut self, kind: u32, low: u32, high: u32) -> String {
        let (a, b) = (self.number(low, high), self.number(low, high));
        let base = match kind % 4 {
            0 => "*".to_owned(),
            1 => a.to_string(),
            2 => format!("{}-{}", a.min(b), a.max(b)),
            _ => format!("{b},{a}"),
        };
        if kind < 4 { base } else { format!("{base}/{}", self.number(1, high / 2)) }
    }
}

/// Schedules made of parts: each kind of part alone in each field, both day fields in each pair of kinds, then every
/// field of any kind.
fn made() -> Vec<String> {
    let mut picks = Picks(391);
    let mut made = Vec::new();
    let mut with = |at: &[usize], kinds: &[u32], picks: &mut Picks| {
        let mut fields = ["0", "0", "*", "*", "*"].map(str::to_owned);
        for (&at, &kind) in at.iter().zip(kinds) {
            let (_, low, high) = FIELDS[at];
            fields[at] = picks.field(kind, low, high);
        }
        made.push(fields.join(" "));
    };
    for kind in 0..8 {
        for at in 0..FIELDS.len() {
            for _ in 0..3 {
                with(&[at], &[kind], &mut picks);
            }
        }
        for other in 0..8 {
            with(&[2, 4], &[kind, other], &mut picks);
        }
    }
    for _ in 0..150 {
        let kinds = [0; 5].map(|_: u32| picks.number(0, 7));
        with(&[0, 1, 2, 3, 4], &kinds, &mut picks);
    }
    // The edges of each field, and one past them.
    for (at, (_, low, high)) in FIELDS.into_iter().enumerate() {
        for edge in [
            format!("{low}"),
            format!("{high}"),
            format!("{low}-{high}"),
            format!("{}", high + 1),
            format!("{low}-{}", high + 1),
            format!("{}/2", high + 1),
            format!("{high}-{low}"),
        ] {
            let mut fields = ["0", "0", "*", "*", "*"].map(str::to_owned);
            fields[at] = edge;
            made.push(fields.join(" "));
        }
    }
    made
}

/// The next runs after [`AFTER`], each asked of [`CronSchedule::matches`]. A day is looked through minute by minute only
/// where the first minute the schedule names is a run: `matches` asks the day the same thing at every minute.
fn next(schedule: &CronSchedule) -> Vec<String> {
    let first =
        u64::from(schedule.hour.allowed.trailing_zeros() * 60 + schedule.minute.allowed.trailing_zeros());
    let today = AFTER.as_millis() / DAY * DAY;
    (0..DAYS)
        .map(|ahead| today + ahead * DAY)
        .filter(|day| schedule.matches(Timestamp::from_millis(day + first * MINUTE)))
        .flat_map(|day| (0..1_440).map(move |minute| Timestamp::from_millis(day + minute * MINUTE)))
        .filter(|at| *at > AFTER && schedule.matches(*at))
        .take(RUNS)
        .map(|at| at.iso8601().replace('T', " ").replace(":00.000Z", ""))
        .collect()
}

/// `value` as JSON in ASCII alone, so that white space nobody sees is seen in the file.
fn json(value: &impl serde::Serialize) -> String {
    let ascii = |c: char| if c.is_ascii() { c.to_string() } else { format!("\\u{:04x}", u32::from(c)) };
    serde_json::to_string(value).unwrap().chars().map(ascii).collect()
}

fn written() -> String {
    // Longer than the page takes, and a deploy takes it.
    let long = format!("{} * * * *", ["0,15,30,45"; 20].join(","));
    let mut seen = BTreeSet::new();
    let lines: Vec<String> = THOUGHT_OF
        .into_iter()
        .map(str::to_owned)
        .chain([long])
        .chain(made())
        .filter(|text| seen.insert(text.clone()))
        .map(|text| match CronSchedule::parse(&text) {
            Ok(schedule) => format!("{{\"schedule\":{},\"runs\":{}}}", json(&text), json(&next(&schedule))),
            Err(error) => format!("{{\"schedule\":{},\"refused\":{}}}", json(&text), json(&error.problem)),
        })
        .collect();
    format!(
        "{{\"after\":{},\"count\":{RUNS},\"answers\":[\n{}\n]}}\n",
        json(&AFTER.iso8601()),
        lines.join(",\n")
    )
}

#[test]
fn cron_answers_json_is_what_the_domain_answers() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/cron_answers.json");
    let wanted = written();
    if std::env::var_os("WEFT_WRITE").is_some() {
        std::fs::write(path, &wanted).unwrap();
    }
    let found = std::fs::read_to_string(path).unwrap_or_default();
    assert!(
        found == wanted,
        "crates/domain/src/cron_answers.json is not what `CronSchedule` answers: run `WEFT_WRITE=1 cargo nextest run -p \
         weft-domain cron_answers`, commit it, and hold weft.sh's cron page to it: `pnpm --dir web/site run test:unit`"
    );
}
