//! A browser, as far as signing in needs one: it keeps each host's cookies, follows redirects itself, sends its
//! forms with their page's `Origin`, and stands in for the person at GitHub (the scenario's fake GitHub hands out
//! the code), on the page of a team that asked them onto it (it joins the first), on the CLI's confirm page (it presses
//! the button) and on the page that lets an MCP client in (it allows it, or says no when told to). It holds a form to its
//! page's `form-action`, as Chrome does, wherever the answers send it on.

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
    /// And what they let it do (decision 0241).
    lets: Lets,
    /// The page that asked them, as it was shown last.
    pub(crate) asked_on: Option<String>,
    /// Whether GitHub was asked to have them choose their account, the last time they were sent there.
    pub(crate) chose_account: bool,
}

/// What a person lets a program do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Lets {
    /// What the page has chosen already.
    AsOffered,
    Everything,
    /// To read these projects alone, ticked by their names.
    Read(Vec<String>),
}

impl Lets {
    /// What the page's form sends once the person has chosen: the value of a radio button, and of each box they ticked.
    fn fields(&self, body: &str) -> String {
        let value = |input: &str| {
            input.split_once("value=\"").and_then(|(_, rest)| rest.split('"').next()).unwrap().to_owned()
        };
        let inputs = || body.split("<input ").skip(1);
        match self {
            Self::AsOffered => {
                let chosen =
                    inputs().find(|input| input.contains("type=\"radio\"") && input.contains(" checked"));
                format!("&access={}", value(chosen.expect("the page has nothing chosen")))
            }
            Self::Everything => "&access=full".to_owned(),
            Self::Read(names) => {
                let ticked = names.iter().map(|name| {
                    let label = format!("<span>{name}</span>");
                    let input =
                        inputs().find(|input| input.contains("type=\"checkbox\"") && input.contains(&label));
                    format!("&project={}", encode(&value(input.expect("the page offers no such project"))))
                });
                format!("&access=some{}", ticked.collect::<String>())
            }
        }
    }
}

/// The page where someone asked onto a team says yes.
const JOIN: &str = "/v1/auth/join";

/// What one request was answered.
struct Answer {
    status: u16,
    location: Option<String>,
    body: String,
    /// The page's `Refresh`, by which it goes on by itself.
    refresh: Option<String>,
    csp: String,
}

/// A form sent from a page, until the browser shows the next one.
struct Form {
    page: String,
    /// The page's Content-Security-Policy.
    csp: String,
    /// What the form sends, until it has.
    fields: Option<String>,
}

impl Form {
    /// Fails where a browser would stay on the page and say nothing: it holds a form's redirects to `form-action`, as it
    /// holds the form's own address, all the way to the next page it shows.
    fn may_go_on_to(&self, to: &str) {
        let allowed = self.csp.split(';').find_map(|part| part.trim().strip_prefix("form-action "));
        let Some(allowed) = allowed else { return };
        let (here, there) = (origin(&self.page), origin(to));
        let may = allowed.split(' ').any(|source| match source {
            "'self'" => here == there,
            source => source == there,
        });
        assert!(may, "a browser does not send the form of {} on to {to}: form-action {allowed}", self.page);
    }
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

/// `scheme://host:port` of `url`.
fn origin(url: &str) -> String {
    let scheme = url.split_once("://").map_or("http", |(scheme, _)| scheme);
    format!("{scheme}://{}", host(url))
}

/// `to`, an address or a path, as met on the page `from`.
fn absolute(from: &str, to: &str) -> String {
    if to.starts_with('/') { format!("{}{to}", origin(from)) } else { to.to_owned() }
}

/// GitHub's own page at `url`: `person` signs in, and is sent back with a code.
fn back_from_github(url: &str, person: &AtGitHub<'_>) -> String {
    let code = person.github.sign_in_as(person.id, person.login, person.orgs, &[]).unwrap();
    if let Some(challenge) = query(url, "code_challenge") {
        person.github.asked_with(&code, &challenge, weft_adapter_crypto::pkce_challenge);
    }
    let back = query(url, "redirect_uri").unwrap();
    format!("{back}?code={code}&state={}", encode(&query(url, "state").unwrap()))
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
        Self {
            http,
            cookies: BTreeMap::new(),
            resolve: BTreeMap::new(),
            lets_programs_in: "allow",
            lets: Lets::AsOffered,
            asked_on: None,
            chose_account: false,
        }
    }

    /// The person says no to a program that asks to be let in.
    pub(crate) fn saying_no(mut self) -> Self {
        self.lets_programs_in = "deny";
        self
    }

    /// The person lets a program that asks do what `lets` says.
    pub(crate) fn letting(mut self, lets: Lets) -> Self {
        self.lets = lets;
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

    /// One request, without following a redirect.
    fn send(&mut self, method: &str, url: &str, form: Option<&str>) -> Answer {
        let cookie = self.cookie_header(url);
        let (address, host) = self.target(url);
        let mut response = if method == "POST" {
            let mut request = self
                .http
                .post(&address)
                .header("content-type", "application/x-www-form-urlencoded")
                // A browser names the page a form was sent from: each form here is its own site's.
                .header("origin", origin(url));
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
        let said = |name: &str| response.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_owned);
        let (location, refresh) = (said("location"), said("refresh"));
        let csp = said("content-security-policy").unwrap_or_default();
        let body = response.body_mut().read_to_string().unwrap_or_default();
        Answer { status: response.status().as_u16(), location, body, refresh, csp }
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
        let (mut url, mut form) = (url.to_owned(), None::<Form>);
        let mut via_github = false;
        for _ in 0..20 {
            if stop(&url) {
                return Page { url, status: 0, body: String::new(), via_github };
            }
            let sent = form.as_ref().and_then(|form| form.fields.as_deref());
            let method = if sent.is_some() { "POST" } else { "GET" };
            let Answer { status, location, body, refresh, csp } = self.send(method, &url, sent);
            if let Some(location) = location.filter(|_| (300..400).contains(&status)) {
                let next = absolute(&url, &location);
                if let Some(form) = &mut form {
                    form.may_go_on_to(&next);
                    form.fields = None;
                }
                url = match (host(&next).as_str(), person) {
                    ("github.test", Some(person)) => {
                        via_github = true;
                        self.chose_account = query(&next, "prompt").as_deref() == Some("select_account");
                        back_from_github(&next, person)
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
            if let Some((to, fields)) = self.pressed(status, &body) {
                let to = absolute(&url, to);
                let pressed = Form { page: url, csp, fields: Some(fields) };
                pressed.may_go_on_to(&to);
                (url, form) = (to, Some(pressed));
                continue;
            }
            // A page that goes on by itself is a page all the same: no form's redirects reach past it.
            if let Some((_, next)) = refresh.as_deref().and_then(|refresh| refresh.split_once("url=")) {
                (url, form) = (absolute(&url, next), None);
                continue;
            }
            return Page { url, status, body, via_github };
        }
        panic!("more than 20 redirects from {url}");
    }

    /// Where the page `body` sends its form once the person has pressed its button, and what it sends.
    fn pressed(&mut self, status: u16, body: &str) -> Option<(&'static str, String)> {
        let has = |page: &str, to: &str| page.contains(&format!("action=\"{to}\""));
        if status != 200 {
            return None;
        }
        if has(body, "/v1/auth/cli") {
            return Some(("/v1/auth/cli", hidden_fields(body)));
        }
        if let Some((first, _)) = body.split_once("</form>").filter(|(first, _)| has(first, JOIN)) {
            return Some((JOIN, hidden_fields(first)));
        }
        if !has(body, "/oauth/authorize") {
            return None;
        }
        self.asked_on = Some(body.to_owned());
        let (decision, access) = (self.lets_programs_in, self.lets.fields(body));
        Some(("/oauth/authorize", format!("{}{access}&decision={decision}", hidden_fields(body))))
    }

    /// Takes another browser's GitHub round trip as its own: the code arrives here, with none of its cookies.
    pub(crate) fn arrive(&mut self, url: &str) -> Page {
        let Answer { status, body, .. } = self.send("GET", url, None);
        Page { url: url.to_owned(), status, body, via_github: false }
    }

    /// Sends a page's form to `url`, as pressing its button does, without following where it leads.
    pub(crate) fn submit(&mut self, url: &str, form: &str) -> Page {
        let Answer { status, body, .. } = self.send("POST", url, Some(form));
        Page { url: url.to_owned(), status, body, via_github: false }
    }

    /// Starts signing in and stops where GitHub would take over: the address GitHub would send it back to.
    pub(crate) fn start_at_github(&mut self, url: &str, person: &AtGitHub<'_>) -> String {
        back_from_github(&self.send("GET", url, None).location.unwrap(), person)
    }
}
