//! The query a build output's routes add on the way to a function: each destination's own, as SvelteKit's Vercel
//! adapter names the page an ISR function renders (`/blog/[slug]?__pathname=$1`), which its `allowQuery` keeps
//! answers by. Vercel merges a destination's query under the request's: a parameter the request has keeps the
//! request's value, and one an earlier destination added keeps that one's. The router gives the function
//! `merge_query(added, the visitor's)`. A name is compared as it is written, so one encoded another way is another
//! parameter.

use super::{OutputOutcome, OutputResolution, Walk};
use crate::merge_query;

impl Walk {
    /// Takes `dest`'s query, under what the walk already has.
    pub(super) fn add_query(&mut self, dest: &str) {
        if let Some((_, query)) = dest.split_once('?').filter(|(_, query)| !query.is_empty()) {
            self.query = merge_query(Some(query), self.query.as_deref());
        }
    }

    /// Where the walk ends: `outcome`, with the headers and query it gathered.
    pub(super) fn resolved(self, outcome: OutputOutcome) -> OutputResolution {
        OutputResolution { outcome, headers: self.headers, query: self.query }
    }
}

#[cfg(test)]
mod tests {
    use crate::{BuildOutput, OutputOutcome, OutputRoute, OutputRoutes, RouteEntry, merge_query};

    #[test]
    fn the_visitors_parameters_win_a_clash_and_the_routes_fill_the_rest() {
        // As the router gives a function its query: the routes' added under the visitor's own.
        let both = merge_query(Some("__pathname=/a&page=1"), Some("page=2&utm=x"));
        assert_eq!(both.as_deref(), Some("__pathname=/a&page=2&utm=x"));
        assert_eq!(merge_query(Some("__pathname=/a"), None).as_deref(), Some("__pathname=/a"));
        // Encoded another way, a name is another parameter, which `allowQuery` does not read as the one it decodes to.
        let encoded = merge_query(Some("__pathname=/a"), Some("%5F%5Fpathname=/b"));
        assert_eq!(encoded.as_deref(), Some("__pathname=/a&%5F%5Fpathname=/b"));
    }

    fn routes(entries: &[(&str, &str)], functions: &[&str]) -> OutputRoutes {
        let routes = entries
            .iter()
            .map(|(src, dest)| {
                let (src, dest) = ((*src).to_owned(), Some((*dest).to_owned()));
                OutputRoute::Route(RouteEntry { src, dest, continue_after: true, ..RouteEntry::default() })
            })
            .collect();
        let functions = functions.iter().map(|f| (*f).to_owned()).collect();
        BuildOutput { routes, functions, ..BuildOutput::default() }.compile().0
    }

    #[test]
    fn a_function_is_given_the_query_its_route_adds() {
        let isr = routes(&[("^(/blog/[^/]+?)$", "/blog/[slug]?__pathname=$1")], &["blog/[slug]"]);
        let resolution = isr.resolve("GET", "/blog/hello", |_| false);
        assert_eq!(resolution.outcome, OutputOutcome::Function("blog/[slug]".to_owned()));
        assert_eq!(resolution.query.as_deref(), Some("__pathname=/blog/hello"));
        assert_eq!(isr.resolve("GET", "/elsewhere", |_| false).query, None);
    }

    #[test]
    fn an_earlier_destinations_parameter_wins_over_a_later_ones() {
        let entries = [("^/a$", "/b?from=a&x=1"), ("^/b$", "/fn?from=b&y=2")];
        let resolution = routes(&entries, &["fn"]).resolve("GET", "/a", |_| false);
        assert_eq!(resolution.outcome, OutputOutcome::Function("fn".to_owned()));
        assert_eq!(resolution.query.as_deref(), Some("y=2&from=a&x=1"));
    }
}
