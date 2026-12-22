//! The path and query of a request the router sends on, as a request line carries them (RFC 9112's origin form): from
//! a slash, with no scheme and no host. The one place the router makes an address to connect to: the host in it is the
//! router's own choice, an app's, and never read out of a path a visitor or a deploy wrote.

use axum::http::Uri;
use axum::http::uri::PathAndQuery;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OriginForm(PathAndQuery);

impl OriginForm {
    /// `path_and_query`, unless it starts with no slash or holds what no request line does.
    pub(crate) fn new(path_and_query: &str) -> Option<Self> {
        if !path_and_query.starts_with('/') {
            return None;
        }
        PathAndQuery::try_from(path_and_query).ok().map(Self)
    }

    /// The address to ask the app listening at `authority` (`127.0.0.1:41000`) for it.
    pub(crate) fn at(self, authority: &str) -> Option<Uri> {
        Uri::builder().scheme("http").authority(authority).path_and_query(self.0).build().ok()
    }

    /// The request's target alone, for a connection already open.
    pub(crate) fn alone(self) -> Uri {
        Uri::from(self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: &str = "127.0.0.1:41000";

    #[test]
    fn no_path_names_the_host_a_request_goes_to() {
        for path in [
            "/@192.0.2.7/latest",
            "//192.0.2.7/latest",
            "/\\192.0.2.7/latest",
            "/http://192.0.2.7/latest",
            "/:80@192.0.2.7/?a=b#c",
        ] {
            let form = OriginForm::new(path).unwrap();
            let uri = form.clone().at(APP).unwrap();
            assert_eq!(uri.authority().map(|a| a.as_str()), Some(APP), "{path}");
            assert_eq!(uri.path_and_query(), form.clone().alone().path_and_query(), "{path}");
            assert_eq!(form.alone().authority(), None, "{path}");
        }
        for path in ["@192.0.2.7/", ":80@192.0.2.7/", "http://192.0.2.7/", "*", "", "a", "?a"] {
            assert_eq!(OriginForm::new(path), None, "{path}");
        }
        assert_eq!(OriginForm::new("/a b"), None, "a space ends a request line's target");
    }

    #[test]
    fn keeps_a_path_and_its_query_as_they_were_written() {
        let uri = OriginForm::new("/a%2Fb/%63//d?x=%2F&y").unwrap().at(APP).unwrap();
        assert_eq!(uri.to_string(), "http://127.0.0.1:41000/a%2Fb/%63//d?x=%2F&y");
    }
}
