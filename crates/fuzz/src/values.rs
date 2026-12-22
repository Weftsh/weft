//! The domain's readers of text a visitor or a repository writes: route patterns (vercel.json's, compiled to the
//! JavaScript regular expressions Vercel uses, look-around included), the names, addresses, version ranges and
//! schedules a request or a deploy file carries, and the progress lines a build's own commands may print.

use weft_domain::{
    CanonicalPath, CronSchedule, CustomDomain, ImageSettings, IpNet, MAX_PROGRESS_LINE, NodeAsk, PathPattern,
    PreviewLabel, Range, RemoteUrl, RequestHost, Timestamp, Version, fill, image_request,
    parse_progress_line,
};

/// A pattern, a path and a destination, split at NUL bytes: a pattern reads or is refused, a path matches it or not,
/// and what it captured fills the destination, in the time libFuzzer allows one input.
pub fn route_pattern(data: &[u8]) {
    let Ok(text) = std::str::from_utf8(data) else { return };
    let mut parts = text.splitn(3, '\0');
    let (pattern, path, destination) =
        (parts.next().unwrap_or_default(), parts.next().unwrap_or("/"), parts.next().unwrap_or("/$1"));
    let Ok(compiled) = PathPattern::parse(pattern) else { return };
    assert_eq!(compiled.source(), pattern);
    if let Some(captures) = compiled.captures(&CanonicalPath::of(path)) {
        let _ = fill(destination, &captures);
    }
}

/// The same text as every value a request or a deploy file may carry, and as a line of a build's log: each reads or
/// is refused, and what reads once reads the same again from how it is written.
pub fn request_values(data: &[u8]) {
    let Ok(text) = std::str::from_utf8(data) else { return };
    if let Some(label) = PreviewLabel::parse(text) {
        assert_eq!(PreviewLabel::parse(&label.to_string()).as_ref(), Some(&label));
    }
    if let Some(host) = RequestHost::parse(text) {
        assert_eq!(RequestHost::parse(&host.to_string()).as_ref(), Some(&host));
    }
    if let Ok(domain) = CustomDomain::parse(text, &["weft.app", "weft.dev"]) {
        assert_eq!(CustomDomain::parse(domain.as_str(), &["weft.app", "weft.dev"]).as_ref(), Ok(&domain));
    }
    if let Ok(net) = IpNet::parse(text) {
        assert_eq!(IpNet::parse(&net.to_string()), Ok(net));
    }
    if let Some(url) = RemoteUrl::parse(text) {
        assert_eq!(RemoteUrl::parse(&url.to_url()).as_ref(), Some(&url), "{text:?} read as {url:?}");
    }
    let settings = ImageSettings::default();
    let _ = image_request(&settings, Some(text), Some(text), Some(text));
    if let Some(version) = Version::parse(text) {
        assert_eq!(Version::parse(&version.to_string()), Some(version));
    }
    if let Ok(range) = Range::parse(text) {
        assert_eq!(Range::parse(range.as_str()).as_ref(), Ok(&range));
        let _ = range.only();
    }
    let _ = NodeAsk::parse(text, "engines.node");
    if let Ok(schedule) = CronSchedule::parse(text) {
        for minute in [0, 59, 60 * 24 * 365] {
            let _ = schedule.matches(Timestamp::from_millis(minute * 60_000));
        }
    }
    progress_line(text);
}

fn progress_line(text: &str) {
    let at = Timestamp::from_millis(0);
    let Some(event) = parse_progress_line(text, at) else { return };
    assert!(text.len() <= MAX_PROGRESS_LINE, "a line of {} bytes read", text.len());
    let mut written = format!("weft:progress step={}", event.step);
    if let Some(sub) = &event.sub_status {
        written.push_str(&format!(" sub={sub}"));
    }
    if let Some((reason, attempt)) = &event.retry {
        written.push_str(&format!(" retry={attempt} reason={reason}"));
    }
    if event.done {
        written.push_str(" done");
    }
    // The first attempt goes unwritten in a line that gives only a reason: written out, it may be too long to read.
    if written.len() <= MAX_PROGRESS_LINE {
        assert_eq!(parse_progress_line(&written, at), Some(event), "{text:?} written as {written:?}");
    }
}
