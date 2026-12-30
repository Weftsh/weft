//! A test that hangs is ended by nextest, and named, before the step it runs in is stopped: the limits of
//! `.config/nextest.toml` against those of CI and of the Mac (issue 2288).

use crate::affected::Plan;
use crate::own_tree::file;

/// Without `terminate-after` nothing ends a test that hangs: CI stops the whole job after its 15 to 25 minutes and names
/// no test, and a person's own run never ends (issue 2288).
#[test]
fn a_test_that_hangs_is_ended_and_named_before_ci_stops_the_job() {
    let config = std::fs::read_to_string(file(".config/nextest.toml")).unwrap();
    let step = 60 * u64::from(Plan::EVERYTHING.gate_minutes());
    let mac = limit_on_a_mac(&std::fs::read_to_string(file(".github/workflows/mac.yml")).unwrap()).unwrap();
    let every = every_test_ended_before(step, mac, &config).unwrap();
    // What waits long on purpose still fails with its own words, and a shake still ends by its own limit.
    for (path, waits) in [
        ("crates/adapters/runc/src/memory_stops_tests.rs", "const FILLS_WITHIN: Duration = "),
        ("xtask/src/shake.rs", "const CEILING: Duration = "),
    ] {
        let code = std::fs::read_to_string(file(path)).unwrap();
        let waits = number_after(&code, &format!("{waits}Duration::from_secs(")).expect(path);
        assert!(every > waits, "a test is ended after {every} s, and {path} waits {waits} s");
    }
    // It would leave servers running in the vendor's account, paid for.
    let cloud = ended_after(&config, "package(weft-adapter-cloud) and test(on_real_)");
    assert_eq!(cloud, Ok(None), "a case in a real cloud account is ended before its servers are removed");
}

/// A section of `.config/nextest.toml` that ends a test after `periods` times `period`.
fn section(period: &str, periods: u64) -> String {
    format!("[profile.default]\nslow-timeout = {{ period = \"{period}\", terminate-after = {periods} }}\n")
}

#[test]
fn a_limit_on_a_mac_is_held_to_the_step_that_runs_it_there() {
    let step = "\n      - name: The tests of xtask\n        timeout-minutes: 15\n        run: tests\n";
    let ends = |periods| ended_before(limit_on_a_mac(step)?, &section("60s", periods), "profile.default]");
    assert_eq!(ends(12), Ok(12 * 60));
    for periods in [15, 17] {
        assert!(ends(periods).is_err_and(|why| why.contains("stops the step after 900 s")), "{periods}");
    }
    let next = "\n      - name: Another\n        timeout-minutes: 15\n";
    for none in [step.replace("15", "${{ x }}"), step.replace("timeout", "no") + next, next.to_owned()] {
        assert!(limit_on_a_mac(&none).is_err(), "{none}");
    }
}

/// All but two of the tests of xtask run on a Mac under the default limit, in the same step (the review of #2318).
#[test]
fn the_default_limit_is_held_to_the_step_on_a_mac_too() {
    let config = |every| {
        let own = |filter, periods| section("60s", periods).replace("[profile.default]", filter);
        let features = own("[[profile.default.overrides]]\nfilter = \"package(weft-features)\"", 10);
        let scripts =
            own("[[profile.default.overrides]]\nfilter = \"test(passes_the_repos_own_tools_lib)\"", 12);
        [section("60s", every), features, scripts].join("\n")
    };
    let held = |every| every_test_ended_before(18 * 60, 15 * 60, &config(every));
    assert_eq!(held(6), Ok(6 * 60));
    assert_eq!(held(14), Ok(14 * 60));
    for every in [15, 16] {
        assert!(held(every).is_err_and(|why| why.contains("stops the step after 900 s")), "{every}");
    }
}

#[test]
fn a_period_in_another_unit_is_not_read_as_seconds() {
    let read = |period| ended_after(&section(period, 10), "profile.default]");
    assert_eq!(read("60s"), Ok(Some(600)));
    for other in ["20m", "1h", "500ms", "1m 30s"] {
        assert!(read(other).is_err_and(|why| why.contains("a period in seconds")), "{other}");
    }
}

/// `grace-period` ends in the same word: how long a test that is ended gets to stop by itself (the review of #2318).
#[test]
fn a_grace_period_is_not_read_as_the_period() {
    let read = |keys: &str| {
        let config = format!("[profile.default]\nslow-timeout = {{ {keys} }}\n");
        ended_after(&config, "profile.default]")
    };
    for keys in [
        r#"grace-period = "5s", period = "60s", terminate-after = 10"#,
        r#"period = "60s", grace-period = "5s", terminate-after = 10"#,
        r#"period = "60s", terminate-after = 10, grace-period = "5s""#,
    ] {
        assert_eq!(read(keys), Ok(Some(600)), "{keys}");
    }
    for keys in [
        r#"grace-period = "5s", period = "20m", terminate-after = 10"#,
        r#"period = "20m", grace-period = "20s", terminate-after = 10"#,
        r#"grace-period = "5s", terminate-after = 10"#,
    ] {
        assert!(read(keys).is_err_and(|why| why.contains("a period in seconds")), "{keys}");
    }
}

/// After how many seconds `config` ends a test that has no limit of its own. Each limit is before the end of every step
/// its tests run in: CI's after `step` seconds, and that of the tests of xtask on a Mac after `mac`.
fn every_test_ended_before(step: u64, mac: u64, config: &str) -> Result<u64, String> {
    ended_before(step, config, "package(weft-features)")?;
    ended_before(mac, config, "test(passes_the_repos_own_tools_lib)")?;
    ended_before(mac, config, "profile.default]")?;
    ended_before(step, config, "profile.default]")
}

/// After how many seconds `config` ends a test, which is before its step is stopped after `step` seconds.
fn ended_before(step: u64, config: &str, named: &str) -> Result<u64, String> {
    let limit = ended_after(config, named)?;
    let late = format!("{named}: a test is ended after {limit:?} s, and CI stops the step after {step} s");
    limit.filter(|limit| *limit < step).ok_or(late)
}

/// After how many seconds `config` ends a test, by the section that holds `named`, or that it never does.
fn ended_after(config: &str, named: &str) -> Result<Option<u64>, String> {
    let limit = config
        .split("\n[")
        .filter(|section| section.lines().any(|line| !line.starts_with('#') && line.contains(named)))
        .find_map(|section| section.lines().find(|line| line.starts_with("slow-timeout = ")))
        .ok_or(format!("no slow-timeout for {named} in .config/nextest.toml"))?;
    // By the whole key, as `grace-period` ends in the same word.
    let period = limit.split(['{', ',', '}']).find_map(|entry| entry.trim().strip_prefix("period = \""));
    let period: Option<u64> = period.and_then(|value| value.strip_suffix("s\"")?.parse().ok());
    let period = period.ok_or(format!("no slow-timeout with a period in seconds: {limit}"))?;
    Ok(number_after(limit, "terminate-after = ").map(|periods| period * periods))
}

/// After how many seconds the step that runs the tests of xtask on a Mac is stopped, as the text of `mac.yml` has it.
fn limit_on_a_mac(mac: &str) -> Result<u64, String> {
    let step = mac.split("\n      - ").find(|step| step.starts_with("name: The tests of xtask\n"));
    let minutes = step.and_then(|step| number_after(step, "\n        timeout-minutes: "));
    Ok(60 * minutes.ok_or("mac.yml: \"The tests of xtask\" has no limit in minutes")?)
}

/// The number that stands right after `words`.
fn number_after(text: &str, words: &str) -> Option<u64> {
    let (_, rest) = text.split_once(words)?;
    rest.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}
