//! Text a route fills from what a request captured, knowing how much of its start the deploy wrote itself. Where a
//! redirect or a rewrite leads is the deploy's to say: a visitor's part may say which page of a place, never which
//! place. A destination the deploy began with a URL's scheme and host names that place; any other is a path on the
//! app's own site, whatever a visitor's part would make of it: text alone cannot say who wrote which end of it.

use std::ops::Range;

/// The characters browsers drop from a URL or read as a slash, which a visitor may hide a second slash behind.
const LEADING: [char; 6] = ['/', '\\', '\t', '\n', '\r', ' '];

/// The characters that end a URL's host and port, a backslash among them, as browsers read it.
const AFTER_THE_HOST: [char; 4] = ['/', '?', '#', '\\'];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Filled {
    text: String,
    /// The parts of `text` the request brought, in order, those it left empty among them: `/:lang/:page` with no
    /// `:lang` is `//` and the page.
    asked: Vec<Range<usize>>,
}

/// Whose the place is that a URL names.
enum Place {
    /// The deploy's: the URL, a visitor's part only ever a name under the host the deploy wrote, or after it.
    Deploys(String),
    /// The deploy wrote no host at all, but a place for the visitor's own.
    Visitors,
    /// A visitor's part that is no part of a host's name stands where one goes.
    Nobodys,
}

impl Filled {
    /// Adds what the deploy itself says: its own words, or the value of a variable it lists.
    pub(crate) fn push_own(&mut self, text: &str) {
        self.text.push_str(text);
    }

    /// Adds what the request brings.
    pub(crate) fn push_asked(&mut self, text: &str) {
        let start = self.text.len();
        self.text.push_str(text);
        self.asked.push(start..self.text.len());
    }

    pub(crate) fn into_text(self) -> String {
        self.text
    }

    /// Where a redirect leads: the URL the deploy names, or one on the app's own site. A path keeps to one slash at
    /// its start, and what a visitor's part would make a URL of its own is a path. A deploy that writes no host, and
    /// has the visitor name one, is taken at its word: whoever follows the link sees where it leads.
    pub(crate) fn into_location(self) -> String {
        let own = self.own();
        if let Some(start) = after_a_web_scheme(own).or_else(|| own.starts_with("//").then_some(2)) {
            return match self.place(start) {
                Place::Deploys(url) => url,
                Place::Visitors => self.text,
                Place::Nobodys => format!("/{}", self.text),
            };
        }
        if names_a_scheme(own) {
            return self.text;
        }
        let path = self.text.trim_start_matches(LEADING);
        let before = self.text.strip_suffix(path).unwrap_or_default();
        if before.matches(['/', '\\']).count() > 1 || names_a_scheme(path) {
            return format!("/{path}");
        }
        self.text
    }

    /// Where a rewrite leads: the `http` or `https` URL the deploy names, or a path from the site's root.
    pub(crate) fn into_destination(self) -> String {
        match self.elsewhere() {
            Some(url) => url,
            None if self.text.starts_with('/') => self.text,
            None => format!("/{}", self.text),
        }
    }

    /// The `http` or `https` URL a rewrite leads to, where the deploy names its host.
    pub(crate) fn elsewhere(&self) -> Option<String> {
        match self.place(after_a_web_scheme(self.own())?) {
            Place::Deploys(url) => Some(url),
            Place::Visitors | Place::Nobodys => None,
        }
    }

    /// Whose the host is that starts at `start` in the text. Where the deploy wrote a host whole and ends it with a
    /// visitor's part (`https://api.example.com$1`), what that part says is a path there, whatever it begins with: read
    /// on as part of the host, it would name another one.
    fn place(&self, start: usize) -> Place {
        let mut from = start;
        for asked in self.asked.iter().filter(|asked| !asked.is_empty() && asked.start >= start) {
            let (before, after) = (self.piece(from..asked.start), self.piece(asked.end..self.text.len()));
            if before.contains(AFTER_THE_HOST) {
                break;
            }
            let part = self.piece(asked.clone());
            let whole = !before.is_empty() && names_a_host(self.piece(start..asked.start));
            // A name in the middle of a host goes before the domain that closes it (`https://v2.api$1.example.com`):
            // `https://api.example.com$1.json` has its host already.
            let rest = after.split(AFTER_THE_HOST).next().unwrap_or_default().trim_start_matches('.');
            let last = rest.is_empty() || rest.starts_with(':') || whole && !rest.contains('.');
            if part.starts_with(AFTER_THE_HOST) && (whole || last && !before.is_empty()) {
                break;
            }
            if last {
                let path = || format!("{}/{part}{after}", self.piece(0..asked.start));
                return if whole { Place::Deploys(path()) } else { Place::Visitors };
            }
            if !part.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')) {
                return Place::Nobodys;
            }
            from = asked.end;
        }
        Place::Deploys(self.text.clone())
    }

    fn piece(&self, at: Range<usize>) -> &str {
        self.text.get(at).unwrap_or_default()
    }

    /// The start of the text, as far as the deploy alone wrote it.
    fn own(&self) -> &str {
        self.asked.first().map_or(self.text.as_str(), |asked| self.piece(0..asked.start))
    }
}

/// Whether `text` is a host the deploy wrote to its end, with a port or without: not the start of one it leaves open
/// (`www.`, `api-`, `shop`), nor a port.
fn names_a_host(text: &str) -> bool {
    text.contains(['.', ':']) && !text.ends_with(['.', '-', ':'])
}

/// Where the host starts in `text`, if it starts with `http://` or `https://`.
fn after_a_web_scheme(text: &str) -> Option<usize> {
    let starts = |scheme: &&str| text.get(..scheme.len()).is_some_and(|s| s.eq_ignore_ascii_case(scheme));
    ["http://", "https://"].iter().find(|scheme| starts(scheme)).map(|scheme| scheme.len())
}

/// Whether `text` starts with a URL's scheme (`https:`, `myapp:`).
fn names_a_scheme(text: &str) -> bool {
    text.split_once(':').is_some_and(|(scheme, _)| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme.bytes().all(|b| b.is_ascii_alphanumeric() || b"+-.\t\n\r".contains(&b))
    })
}

#[cfg(test)]
#[path = "filled_tests.rs"]
mod tests;
