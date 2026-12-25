//! Why there is no screenshot, told without the grant that lets Chrome past the preview's sign-in (decision 0084).

use weft_ports::{CommandError, CommandOutcome};
use weft_testkit::TempDir;

use super::tests::{HOST, Images, KEY, NOW_MS};
use super::*;

/// A Chrome that draws nothing: how its run ends is `ends`'s to say, from the address it was handed.
struct Undrawn<F>(F);

impl<F: Fn(&str) -> Result<CommandOutcome, String>> CommandRunner for Undrawn<F> {
    fn run(&self, spec: &CommandSpec<'_>) -> Result<CommandOutcome, CommandError> {
        let url = spec.command.rsplit(' ').next().unwrap().trim_matches('\'');
        (self.0)(url).map_err(|reason| CommandError { command: spec.command.to_owned(), reason })
    }
}

/// Why there is no picture of a Chrome whose run `ends` so.
fn why(ends: impl Fn(&str) -> Result<CommandOutcome, String>) -> String {
    let data = TempDir::new("agent-screenshot-grant");
    let camera = Camera {
        data_dir: data.path(),
        image: "chrome:1",
        router: "http://127.0.0.1:8080",
        images: Some(&Images::chromedp()),
        runner: &Undrawn(ends),
    };
    let revision = RevisionId::parse("rev_1").unwrap();
    camera.take(HOST, &revision, KEY, || Timestamp::from_millis(NOW_MS)).unwrap_err()
}

fn printed(said: String, timed_out: bool) -> CommandOutcome {
    CommandOutcome { succeeded: false, exit_code: Some(1), timed_out, output_tail: said }
}

#[test]
fn quotes_the_address_chrome_was_handed_without_its_grant() {
    assert_eq!(
        why(|url| Ok(printed(format!("starting\ncannot open {url}\n"), false))),
        "no screenshot: Chrome said `cannot open http://x--shop.preview.test:8080/?weft-smoke=[redacted]`"
    );
    assert_eq!(
        why(|url| Ok(printed(format!("cannot open {url}"), true))),
        "no screenshot: Chrome took longer than 60 s, and last said \
         `cannot open http://x--shop.preview.test:8080/?weft-smoke=[redacted]`"
    );
    assert_eq!(
        why(|url| Err(format!("cannot run `chrome {url}`: no such file"))),
        "no screenshot: Chrome did not start: \
         cannot run `chrome http://x--shop.preview.test:8080/?weft-smoke=[redacted]`: no such file"
    );
}

#[test]
fn leaves_the_grant_out_in_whatever_form_chrome_prints_it() {
    let until = NOW_MS / 1_000 + SMOKE_GRANT_SECONDS;
    let grant =
        smoke_grant(HOST, until, |said| HmacSha256::derived_from(KEY, SMOKE_GRANT_PURPOSE).sign(said));
    let (_, tag) = grant.split_once('.').unwrap();
    for (line, told) in [
        (format!("bad value {grant}, given up"), "bad value [redacted], given up"),
        (format!("from {grant} to /?weft-smoke={grant}"), "from [redacted] to /?weft-smoke=[redacted]"),
        (format!("tag {tag}!"), "tag [redacted]!"),
        (format!("weft-smoke={until}%2E{tag}"), "weft-smoke=[redacted]%2E[redacted]"),
        (format!("open /?weft-smoke={}", &grant[..grant.len() - 1]), "open /?weft-smoke=[redacted]"),
        (format!("open /?weft-smoke={until}.{}", &tag[..6]), "open /?weft-smoke=[redacted]"),
        (format!("tag {}", &tag[..20]), "tag [redacted]"),
    ] {
        let why = why(|url| {
            assert!(url.ends_with(&grant), "the grant of this test is the one Chrome was handed: {url}");
            Ok(printed(line.clone(), false))
        });
        assert_eq!(why, format!("no screenshot: Chrome said `{told}`"));
        let left = tag.as_bytes().windows(6).find(|part| why.contains(std::str::from_utf8(part).unwrap()));
        assert_eq!(left, None, "of the tag, in {why}");
    }
}
