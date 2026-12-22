//! Where a sign-in's code may go (decisions 0161 and 0241): to a program on the person's own machine, or to one of the few
//! AI products' own pages this control plane knows, each written here letter for letter. Nothing else takes a code.

use super::{ClientRefused, LONGEST_REDIRECT};

/// The page an AI product on the web has a code brought to.
#[derive(Debug, PartialEq, Eq)]
pub struct WebRedirect {
    uri: &'static str,
    /// The site it is on, which is what the page that asks a person names: the client's own name is only its claim.
    pub site: &'static str,
}

/// Every address on the web a code may go to, matched whole: no wildcard, no other path, port, query or spelling. Each
/// is a page of a product that ties the code to the browser that asked for it; adding one is a change to decision 0241's
/// threat model.
pub const WEB_REDIRECTS: [WebRedirect; 2] = [
    WebRedirect { uri: "https://claude.ai/api/mcp/auth_callback", site: "claude.ai" },
    WebRedirect { uri: "https://claude.com/api/mcp/auth_callback", site: "claude.com" },
];

/// Those pages, for whoever registers with another.
pub(super) fn known() -> String {
    WEB_REDIRECTS.each_ref().map(|page| page.uri).join(" or ")
}

/// Where a code goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Redirect {
    OwnMachine(LoopbackRedirect),
    Web(&'static WebRedirect),
}

impl Redirect {
    /// The redirect a sign-in asks for.
    #[must_use]
    pub fn parse(uri: &str) -> Option<Self> {
        Self::web(uri).or_else(|| LoopbackRedirect::parse(uri).ok().map(Self::OwnMachine))
    }

    /// A redirect as a client registers it, one on the person's machine with or without its port.
    #[must_use]
    pub fn registered(uri: &str) -> Option<Self> {
        Self::web(uri).or_else(|| LoopbackRedirect::registered(uri).map(Self::OwnMachine))
    }

    fn web(uri: &str) -> Option<Self> {
        WEB_REDIRECTS.iter().find(|known| known.uri == uri).map(Self::Web)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::OwnMachine(program) => program.as_str(),
            Self::Web(page) => page.uri,
        }
    }

    /// The site the code goes to; `None` for a program on the person's own machine.
    #[must_use]
    pub const fn site(&self) -> Option<&'static str> {
        match self {
            Self::OwnMachine(_) => None,
            Self::Web(page) => Some(page.site),
        }
    }

    /// Where it goes, as the page that asks the person shows it: `127.0.0.1:53682`, or `claude.ai`.
    #[must_use]
    pub fn place(&self) -> String {
        match self {
            Self::OwnMachine(program) => program.listener(),
            Self::Web(page) => page.site.to_owned(),
        }
    }

    /// The origins the page that sends the browser there names in its policy, which holds every redirect after it too. A
    /// product known by two sites may send its own page on from one to the other.
    #[must_use]
    pub fn origins(&self) -> Vec<String> {
        match self {
            Self::OwnMachine(program) => vec![program.origin()],
            Self::Web(_) => WEB_REDIRECTS.iter().map(|page| format!("https://{}", page.site)).collect(),
        }
    }

    /// Whether a sign-in may ask for `asked` under this registered redirect.
    pub(super) fn admits(&self, asked: &Self) -> bool {
        match (self, asked) {
            (Self::OwnMachine(registered), Self::OwnMachine(asked)) => registered.admits(asked),
            (Self::Web(registered), Self::Web(asked)) => registered == asked,
            _ => false,
        }
    }

    /// This redirect with `params` added as its query, each value percent-encoded.
    #[must_use]
    pub fn with(&self, params: &[(&str, &str)]) -> String {
        let query: Vec<String> =
            params.iter().map(|(name, value)| format!("{name}={}", encoded(value))).collect();
        format!("{}?{}", self.as_str(), query.join("&"))
    }
}

/// A redirect a program on the person's own machine listens on (RFC 8252's loopback redirect): `127.0.0.1` or
/// `localhost` (never `[::1]`, which a page's Content-Security-Policy cannot name), a port, and a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopbackRedirect {
    uri: String,
    host: String,
    port: Option<u16>,
    path: String,
}

impl LoopbackRedirect {
    /// The redirect a sign-in asks for: `http://127.0.0.1:<port>/<path>` or `http://localhost:<port>/<path>`, with
    /// the port the client listens on for this one, from 1024 (no leading zero), and a path of letters, digits,
    /// `-._~/` and percent escapes; nothing else.
    pub fn parse(uri: &str) -> Result<Self, ClientRefused> {
        Self::registered(uri).filter(|redirect| redirect.port.is_some()).ok_or(ClientRefused::NoRedirect)
    }

    /// A redirect as a client registers it: the same, with or without a port, since the client picks its port at
    /// each sign-in (RFC 8252, section 7.3).
    #[must_use]
    pub fn registered(uri: &str) -> Option<Self> {
        let rest = uri.strip_prefix("http://").filter(|_| uri.len() <= LONGEST_REDIRECT)?;
        let (authority, path) = rest.split_at(rest.find('/')?);
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => (host, Some(port_of(port)?)),
            None => (authority, None),
        };
        (matches!(host, "127.0.0.1" | "localhost") && plain_path(path)).then(|| Self {
            uri: uri.to_owned(),
            host: host.to_owned(),
            port,
            path: path.to_owned(),
        })
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.uri
    }

    /// Where on the person's machine it listens, as the page that asks them shows it: `127.0.0.1:53682`.
    #[must_use]
    pub fn listener(&self) -> String {
        self.port.map_or_else(|| self.host.clone(), |port| format!("{}:{port}", self.host))
    }

    /// Its origin, which the page that sends the browser there names in its policy: `http://127.0.0.1:53682`.
    #[must_use]
    pub fn origin(&self) -> String {
        format!("http://{}", self.listener())
    }

    /// Whether a sign-in may ask for `asked` under this registered redirect: the same host and path, on any port.
    fn admits(&self, asked: &Self) -> bool {
        self.host == asked.host && self.path == asked.path
    }
}

/// A port a program may listen on without root: 1024 to 65535, written as a browser writes it.
fn port_of(port: &str) -> Option<u16> {
    let written =
        (4..=5).contains(&port.len()) && !port.starts_with('0') && port.bytes().all(|b| b.is_ascii_digit());
    port.parse::<u16>().ok().filter(|p| written && *p >= 1024)
}

fn plain_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.iter().enumerate().all(|(at, b)| match b {
        b'%' => bytes.get(at + 1..at + 3).is_some_and(|hex| hex.iter().all(u8::is_ascii_hexdigit)),
        b => b.is_ascii_alphanumeric() || b"-._~/".contains(b),
    })
}

/// `value` percent-encoded for a query: unreserved characters as they are, every other byte escaped.
fn encoded(value: &str) -> String {
    value
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}
