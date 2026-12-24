//! The names the front door passes on, held to the Caddyfile's sites (decision 0269). nginx on weft-sh splits port 443 by
//! name and passes port 80 on, both to Caddy on 127.0.0.1, and takes the names from the two files read here. A site that is
//! in the Caddyfile alone cannot be reached, and a name that is in these alone has no certificate.

use std::path::Path;

pub(super) const CADDYFILE: &str = ".github/deploy/Caddyfile";
/// What nginx includes in the `map` on `$ssl_preread_server_name`: a name and where it goes, on each line.
pub(super) const HTTPS: &str = ".github/deploy/nginx/https-names.map";
/// What nginx includes in the port 80 `server` that passes to Caddy: one `server_name`.
pub(super) const HTTP: &str = ".github/deploy/nginx/http-names.conf";
/// Where an `http://` site sends every name it has.
const SENT_ON: &str = "https://{host}{uri}";

pub(super) fn shape(root: &Path) -> Vec<String> {
    let read =
        |rel: &str| std::fs::read_to_string(root.join(rel)).map_err(|e| format!("{rel} cannot be read: {e}"));
    match (read(CADDYFILE), read(HTTPS), read(HTTP)) {
        (Ok(caddyfile), Ok(https), Ok(http)) => problems(&caddyfile, &https, &http),
        (caddyfile, https, http) => [caddyfile, https, http].into_iter().filter_map(Result::err).collect(),
    }
}

pub(super) fn problems(caddyfile: &str, https: &str, http: &str) -> Vec<String> {
    let sites = Sites::of(caddyfile);
    let (served, unreadable): (Vec<&str>, Vec<&str>) = sites.https.iter().partition(|name| is_ours(name));
    let mut problems: Vec<String> = unreadable
        .iter()
        .map(|name| {
            format!(
                "{CADDYFILE}: `{name}` cannot be passed on: the front door knows weft.sh and the names under it, each \
                 written out as a site of its own, `https://<name>`"
            )
        })
        .collect();
    problems.extend(map_problems(https, &served, sites.https_port));
    problems.extend(server_name_problems(http, &served));
    problems.extend(served.iter().filter(|name| !sites.sent_on.contains(name)).map(|name| {
        format!(
            "{CADDYFILE}: no `http://{name}` site sends it on to https: add `http://{name}` to the one that says \
             `redir {SENT_ON} 308`"
        )
    }));
    problems
}

/// `weft.sh` or a name under it, written out in lower case.
fn is_ours(name: &str) -> bool {
    let plain = |label: &str| {
        !label.is_empty() && label.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    name == "weft.sh" || name.strip_suffix(".weft.sh").is_some_and(|under| under.split('.').all(plain))
}

/// The words of a line before its comment. In nginx's files and Caddy's alike a `#` starts one where a word would start.
fn words(line: &str) -> Vec<&str> {
    line.split_whitespace().take_while(|word| !word.starts_with('#')).collect()
}

/// The names the Caddyfile has sites for.
struct Sites<'a> {
    https_port: &'a str,
    /// Those it serves by TLS, and so has a certificate for.
    https: Vec<&'a str>,
    /// Those with an `http://` site that sends every request on to `https://`.
    sent_on: Vec<&'a str>,
}

impl<'a> Sites<'a> {
    fn of(text: &'a str) -> Self {
        let (mut http_port, mut https_port) = ("80", "443");
        // Every site's addresses, those of the sites that send on, and those of the block being read. Addresses may go on
        // over lines, so what stands outside every block is kept until one opens.
        let (mut all, mut sending, mut site) = (Vec::new(), Vec::new(), Vec::new());
        let mut depth = 0_usize;
        for line in text.lines() {
            match words(line).as_slice() {
                ["}"] => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        site.clear();
                    }
                }
                [before @ .., "{"] => {
                    if depth == 0 {
                        site.extend(before.iter().flat_map(|word| word.split(',')).filter(|a| !a.is_empty()));
                        // A snippet, `(name)`, is no site.
                        if !site.first().is_some_and(|first: &&str| first.starts_with('(')) {
                            all.extend_from_slice(&site);
                        }
                    }
                    depth += 1;
                }
                outside if depth == 0 => {
                    site.extend(outside.iter().flat_map(|word| word.split(',')).filter(|a| !a.is_empty()));
                }
                ["http_port", port] if site.is_empty() => http_port = port,
                ["https_port", port] if site.is_empty() => https_port = port,
                ["redir", SENT_ON, ..] | ["redir", "*", SENT_ON, ..] if depth == 1 => {
                    sending.extend_from_slice(&site);
                }
                _ => {}
            }
        }
        // What no block followed: a site without braces, or an `import` of sites from elsewhere.
        all.extend(site);
        let named = |of: &[&'a str], tls: bool| {
            let port = if tls { https_port } else { http_port };
            of.iter().filter_map(|address| name_of(address, tls, port)).collect()
        };
        Self { https_port, https: named(&all, true), sent_on: named(&sending, false) }
    }
}

/// The name in a site's address, when nginx's traffic can reach it: over TLS or not, as asked, and on Caddy's own port. One
/// that says neither `http://` nor `https://` is served by TLS.
fn name_of<'a>(address: &'a str, tls: bool, own_port: &str) -> Option<&'a str> {
    let rest = match address.strip_prefix("http://") {
        Some(_) if tls => return None,
        Some(rest) => rest,
        None if tls => address.strip_prefix("https://").unwrap_or(address),
        None => return None,
    };
    let host = rest.split_once('/').map_or(rest, |(host, _path)| host);
    match host.split_once(':') {
        Some((_, port)) if port != own_port && port.bytes().all(|b| b.is_ascii_digit()) => None,
        Some((name, _)) => Some(name),
        None => Some(host),
    }
}

fn no_certificate(name: &str) -> String {
    format!(
        "take out `{name}`: {CADDYFILE} has no `https://{name}` site, which is where its certificate comes from"
    )
}

fn map_problems(text: &str, served: &[&str], port: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let mut seen = Vec::new();
    for (at, line) in (1..).zip(text.lines()) {
        let words = words(line);
        let why = match words.as_slice() {
            [] => continue,
            [name, to] if is_ours(name) && to.find(';') == Some(to.len() - 1) => {
                let twice = seen.contains(name);
                seen.push(*name);
                if twice {
                    format!("take out this line: `{name}` stands here twice")
                } else if !served.contains(name) {
                    no_certificate(name)
                } else if *to != format!("127.0.0.1:{port};") {
                    format!("this line has to be `{name} 127.0.0.1:{port};`, where Caddy listens")
                } else {
                    continue;
                }
            }
            _ => format!(
                "take out `{}`: each line is `<name> 127.0.0.1:{port};`, with weft.sh or a name under it, and nothing \
                 else stands here",
                words.join(" ")
            ),
        };
        problems.push(format!("{HTTPS}:{at}: {why}"));
    }
    problems.extend(served.iter().filter(|name| !seen.contains(name)).map(|name| {
        format!("{HTTPS}: add the line `{name} 127.0.0.1:{port};`: {CADDYFILE} has a site for it that nobody can reach")
    }));
    problems
}

fn server_name_problems(text: &str, served: &[&str]) -> Vec<String> {
    let whole = format!("`server_name {};`", served.join(" "));
    let mut all =
        (1..).zip(text.lines()).flat_map(|(at, line)| words(line).into_iter().map(move |w| (at, w)));
    match all.next() {
        Some((_, "server_name")) => {}
        Some((at, word)) => {
            return vec![format!("{HTTP}:{at}: take out `{word}`: {whole} is all that stands here")];
        }
        None => return vec![format!("{HTTP}: add the line {whole}")],
    }
    let mut problems = Vec::new();
    let mut seen = Vec::new();
    let mut ended = false;
    for (at, word) in all.by_ref() {
        let name = word.strip_suffix(';').unwrap_or(word);
        if seen.contains(&name) {
            problems.push(format!("{HTTP}:{at}: take out one `{name}`: it stands here twice"));
        } else if !is_ours(name) {
            problems.push(format!(
                "{HTTP}:{at}: take out `{name}`: only weft.sh and names under it, each written out, stand here"
            ));
        } else if !served.contains(&name) {
            problems.push(format!("{HTTP}:{at}: {}", no_certificate(name)));
        }
        seen.push(name);
        ended = word.ends_with(';');
        if ended {
            break;
        }
    }
    if !ended {
        problems.push(format!("{HTTP}: `server_name` has to end in `;`: {whole}"));
    }
    if let Some((at, word)) = all.next() {
        problems.push(format!("{HTTP}:{at}: take out `{word}`: {whole} is all that stands here"));
    }
    problems.extend(served.iter().filter(|name| !seen.contains(name)).map(|name| {
        format!("{HTTP}: `{name}` is missing, and {CADDYFILE} has a site for it: the line is {whole}")
    }));
    problems
}
