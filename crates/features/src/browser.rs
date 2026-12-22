//! A browser, as far as signing in needs one: it keeps each host's cookies, follows redirects itself, sends its
//! forms with their page's `Origin`, and stands in for the person at GitHub (the scenario's fake GitHub hands out
//! the code), on the page of a team that asked them onto it (it joins the first), on the CLI's confirm page (it presses
//! the button) and on the page that lets an MCP client in (it allows it, or says no when told to).

use std::collections::BTreeMap;

use weft_adapter_fakes::FakeGitHub;

/// Where a browser ended up: the status and body of the last page, and its address.
#[derive(Debug, Clone)]
pub(crate) struct Page {
    pub(crate) url: String,
    pub(crate) status: u16,
    pub(crate) body: String,
    /// Whether the browser went through GitHub's sign-in on the way.
    pub(crate) via_github: bool,
}

#[derive(Debug)]
pub(crate) struct Browser {
    http: ureq::Agent,
    /// Per host, each cookie's value.
    cookies: BTreeMap<String, BTreeMap<String, String>>,
    /// Hosts that are not in DNS, and the address that answers for them (as `curl --resolve`).
    resolve: BTreeMap<String, String>,
    /// What the person answers a program that asks to be let in: `allow` or `deny` (decision 0161).
    lets_programs_in: &'static str,
}

/// Who signs in when the browser reaches GitHub.
pub(crate) struct AtGitHub<'a> {
    pub(crate) github: &'a FakeGitHub,
    pub(crate) id: u64,
    pub(crate) login: &'a str,
    /// The GitHub organisations they belong to.
    pub(crate) orgs: &'a [&'a str],
}

fn host(url: &str) -> String {
    url.split_once("://")
        .map_or(url, |(_, rest)| rest)
        .split(['/', '?'])
        .next()
        .unwrap_or_default()
        .to_owned()
}

fn query(url: &str, name: &str) -> Option<String> {
    let query = url.split_once('?')?.1;
    let raw = query.split('&').find_map(|pair| pair.strip_prefix(&format!("{name}=")))?;
    let mut out = Vec::new();
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            out.push(u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?, 16).ok()?);
            i += 3;
        } else {
            out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// A page's hidden inputs as the form sends them.
fn hidden_fields(body: &str) -> String {
    let unescape = |text: &str| {
        text.replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
    };
    body.split("<input type=\"hidden\" name=\"")
        .skip(1)
        .filter_map(|input| {
            let (name, rest) = input.split_once("\" value=\"")?;
            let value = rest.split_once('"')?.0;
            Some(format!("{name}={}", encode(&unescape(value))))
        })
        .collect::<Vec<_>>()
        .join("&")
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => char::from(b).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

impl Browser {
    pub(crate) fn new() -> Self {
        let http = ureq::Agent::config_builder().http_status_as_error(false).max_redirects(0).build().into();
        Self { http, cookies: BTreeMap::new(), resolve: BTreeMap::new(), lets_programs_in: "allow" }
    }

    /// The person says no to a program that asks to be let in.
    pub(crate) fn saying_no(mut self) -> Self {
        self.lets_programs_in = "deny";
        self
    }

    /// Reaches every host ending in `suffix` at `address`, keeping the host in the `Host` header.
    pub(crate) fn resolving(mut self, suffix: &str, address: &str) -> Self {
        self.resolve.insert(suffix.to_owned(), address.to_owned());
        self
    }

    /// Takes `other`'s cookie `name` for host `from`, and sends it to `to`: a stolen cookie, used elsewhere.
    pub(crate) fn take_cookie(&mut self, other: &Self, from: &str, to: &str, name: &str) {
        let value = other.cookies.get(from).and_then(|jar| jar.get(name)).cloned().unwrap_or_default();
        self.cookies.entry(to.to_owned()).or_default().insert(name.to_owned(), value);
    }

    /// The address to connect to for `url`, and the `Host` to send, for hosts this browser resolves itself.
    fn target(&self, url: &str) -> (String, Option<String>) {
        let host = host(url);
        let name = host.split(':').next().unwrap_or_default();
        match self.resolve.iter().find(|(suffix, _)| name.ends_with(suffix.as_str())) {
            Some((_, address)) => (url.replacen(&host, address, 1), Some(host)),
            None => (url.to_owned(), None),
        }
    }

    fn cookie_header(&self, url: &str) -> Option<String> {
        let jar = self.cookies.get(&host(url))?;
        (!jar.is_empty()).then(|| jar.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("; "))
    }

    fn keep_cookies(&mut self, url: &str, response: &ureq::http::Response<ureq::Body>) {
        let jar = self.cookies.entry(host(url)).or_default();
        for header in response.headers().get_all("set-cookie").iter().filter_map(|v| v.to_str().ok()) {
            let first = header.split(';').next().unwrap_or_default();
            let Some((name, value)) = first.split_once('=') else { continue };
            if value.is_empty() || header.contains("Max-Age=0") {
                jar.remove(name.trim());
            } else {
                jar.insert(name.trim().to_owned(), value.to_owned());
            }
        }
    }

    /// One request, without following a redirect: the status, the `Location`, the body.
    fn send(&mut self, method: &str, url: &str, form: Option<&str>) -> (u16, Option<String>, String) {
        let cookie = self.cookie_header(url);
        // A browser names the page a form was sent from: each form here is its own site's.
        let origin = url.split_once("://").map(|(scheme, rest)| format!("{scheme}://{}", host(rest)));
        let (address, host) = self.target(url);
        let mut response = if method == "POST" {
            let mut request = self
                .http
                .post(&address)
                .header("content-type", "application/x-www-form-urlencoded")
                .header("origin", origin.unwrap_or_default());
            if let Some(cookie) = &cookie {
                request = request.header("cookie", cookie);
            }
            if let Some(host) = &host {
                request = request.header("host", host);
            }
            request.send(form.unwrap_or_default()).unwrap()
        } else {
            let mut request = self.http.get(&address).header("accept", "text/html,application/xhtml+xml");
            if let Some(cookie) = &cookie {
                request = request.header("cookie", cookie);
            }
            if let Some(host) = &host {
                request = request.header("host", host);
            }
            request.call().unwrap()
        };
        self.keep_cookies(url, &response);
        let location = response.headers().get("location").and_then(|v| v.to_str().ok()).map(str::to_owned);
        let body = response.body_mut().read_to_string().unwrap_or_default();
        (response.status().as_u16(), location, body)
    }

    /// Opens `url` and follows where it leads, signing in at GitHub as `person` and confirming the CLI's
    /// sign-in when asked, until a page that is not a redirect.
    pub(crate) fn visit(&mut self, url: &str, person: Option<&AtGitHub<'_>>) -> Page {
        self.visit_until(url, person, |_| false)
    }

    /// The same, stopping before it opens an address `stop` picks out: that address is the page's.
    pub(crate) fn visit_until(
        &mut self,
        url: &str,
        person: Option<&AtGitHub<'_>>,
        stop: impl Fn(&str) -> bool,
    ) -> Page {
        let (mut method, mut url, mut form) = ("GET", url.to_owned(), None::<String>);
        let mut via_github = false;
        for _ in 0..20 {
            if stop(&url) {
                return Page { url, status: 0, body: String::new(), via_github };
            }
            let (status, location, body) = self.send(method, &url, form.as_deref());
            if let Some(location) = location.filter(|_| (300..400).contains(&status)) {
                let next = if location.starts_with('/') {
                    format!(
                        "{}{location}",
                        url.split_once("://").map(|(s, r)| format!("{s}://{}", host(r))).unwrap_or_default()
                    )
                } else {
                    location
                };
                (method, form) = ("GET", None);
                url = match (host(&next).as_str(), person) {
                    ("github.test", Some(person)) => {
                        via_github = true;
                        let code =
                            person.github.sign_in_as(person.id, person.login, person.orgs, &[]).unwrap();
                        let back = query(&next, "redirect_uri").unwrap();
                        format!("{back}?code={code}&state={}", encode(&query(&next, "state").unwrap()))
                    }
                    // Nobody is there to sign in: the browser waits on GitHub's page.
                    ("github.test", None) => {
                        let body = "GitHub sign-in".to_owned();
                        return Page { url: next, status: 200, body, via_github: true };
                    }
                    _ => next,
                };
                continue;
            }
            if status == 200 && body.contains("action=\"/v1/auth/cli\"") {
                let field = |name: &str| {
                    let marker = format!("name=\"{name}\" value=\"");
                    body.split_once(&marker)
                        .and_then(|(_, rest)| rest.split_once('"'))
                        .map(|(v, _)| v.to_owned())
                };
                form = Some(format!("port={}&state={}", field("port").unwrap(), field("state").unwrap()));
                method = "POST";
                url = format!("{}/v1/auth/cli", url.split_once("/v1/").unwrap().0);
                continue;
            }
            if let Some((first, _)) = body.split_once("</form>").filter(|_| status == 200)
                && first.contains("action=\"/v1/auth/join\"")
            {
                form = Some(hidden_fields(first));
                method = "POST";
                url = format!("{}/v1/auth/join", url.split_once("/v1/").unwrap().0);
                continue;
            }
            if status == 200 && body.contains("action=\"/oauth/authorize\"") {
                form = Some(format!("{}&decision={}", hidden_fields(&body), self.lets_programs_in));
                method = "POST";
                url = format!("{}/oauth/authorize", url.split_once("/oauth/").unwrap().0);
                continue;
            }
            return Page { url, status, body, via_github };
        }
        panic!("more than 20 redirects from {url}");
    }

    /// Takes another browser's GitHub round trip as its own: the code arrives here, with none of its cookies.
    pub(crate) fn arrive(&mut self, url: &str) -> Page {
        let (status, _, body) = self.send("GET", url, None);
        Page { url: url.to_owned(), status, body, via_github: false }
    }

    /// Sends a page's form to `url`, as pressing its button does, without following where it leads.
    pub(crate) fn submit(&mut self, url: &str, form: &str) -> Page {
        let (status, _, body) = self.send("POST", url, Some(form));
        Page { url: url.to_owned(), status, body, via_github: false }
    }

    /// Starts signing in and stops where GitHub would take over: the address GitHub would send it back to.
    pub(crate) fn start_at_github(&mut self, url: &str, person: &AtGitHub<'_>) -> String {
        let (_, location, _) = self.send("GET", url, None);
        let at_github = location.unwrap();
        let code = person.github.sign_in_as(person.id, person.login, person.orgs, &[]).unwrap();
        let back = query(&at_github, "redirect_uri").unwrap();
        format!("{back}?code={code}&state={}", encode(&query(&at_github, "state").unwrap()))
    }
}
