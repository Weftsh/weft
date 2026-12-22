//! Text a route fills from what a request captured, knowing how much of its start the deploy wrote itself. Where a
//! redirect or a rewrite leads is the deploy's to say: a visitor's part may say which page of a place, never which
//! place. A destination the deploy began with a URL's scheme and host names that place; any other is a path on the
//! app's own site, whatever a visitor's part would make of it: text alone cannot say who wrote which end of it.

/// The characters browsers drop from a URL or read as a slash, which a visitor may hide a second slash behind.
const LEADING: [char; 6] = ['/', '\\', '\t', '\n', '\r', ' '];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Filled {
    text: String,
    /// How much of `text`'s start the deploy wrote, once a place for something of the request's follows it, filled or
    /// not: `/:lang/:page` with no `:lang` is `//` and the page.
    own: Option<usize>,
}

impl Filled {
    /// Adds what the deploy itself says: its own words, or the value of a variable it lists.
    pub(crate) fn push_own(&mut self, text: &str) {
        self.text.push_str(text);
    }

    /// Adds what the request brings.
    pub(crate) fn push_asked(&mut self, text: &str) {
        self.own.get_or_insert(self.text.len());
        self.text.push_str(text);
    }

    pub(crate) fn into_text(self) -> String {
        self.text
    }

    /// Where a redirect leads: the URL the deploy names, or one on the app's own site. A path keeps to one slash at
    /// its start, and what a visitor's part would make a URL of its own is a path.
    pub(crate) fn into_location(self) -> String {
        let own = self.own();
        if names_a_scheme(own) || own.starts_with("//") {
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
        let names =
            |scheme: &str| self.own().get(..scheme.len()).is_some_and(|s| s.eq_ignore_ascii_case(scheme));
        if self.text.starts_with('/') || names("http://") || names("https://") {
            return self.text;
        }
        format!("/{}", self.text)
    }

    /// The start of the text, as far as the deploy alone wrote it.
    fn own(&self) -> &str {
        self.own.and_then(|len| self.text.get(..len)).unwrap_or(&self.text)
    }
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
