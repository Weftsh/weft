use super::*;

fn redirect(source: &str, destination: &str, permanent: Option<bool>) -> HighRedirect {
    HighRedirect { source: source.to_owned(), destination: destination.to_owned(), permanent, status: None }
}

fn rewrite(source: &str, destination: &str) -> HighRewrite {
    HighRewrite { source: source.to_owned(), destination: destination.to_owned() }
}

fn moved_to(route: &OutputRoute) -> Option<(&str, &str, u16)> {
    let OutputRoute::Route(entry) = route else { return None };
    let (_, location) = entry.headers.iter().find(|(name, _)| name == "Location")?;
    Some((entry.src.as_str(), location.as_str(), entry.status?))
}

fn rewritten(route: &OutputRoute) -> Option<(&str, &str)> {
    let OutputRoute::Route(entry) = route else { return None };
    Some((entry.src.as_str(), entry.dest.as_deref()?))
}

#[test]
fn writes_the_trailing_slash_routes_routing_utils_writes() {
    let always = transformed(Some(true), &[], &[]).routes;
    assert_eq!(always.first(), Some(&OutputRoute::Route(entry("^/\\.well-known(?:/.*)?$"))));
    assert_eq!(always.get(1).and_then(moved_to), Some(("^/((?:[^/]+/)*[^/\\.]+)$", "/$1/", 308)));
    assert_eq!(always.get(2).and_then(moved_to), Some(("^/((?:[^/]+/)*[^/]+\\.\\w+)/$", "/$1", 308)));
    let never = transformed(Some(false), &[], &[]).routes;
    assert_eq!(never.first().and_then(moved_to), Some(("^/(.*)\\/$", "/$1", 308)));
    assert_eq!(transformed(None, &[], &[]).routes, vec![OutputRoute::Phase("filesystem".to_owned())]);
}

#[test]
fn redirects_with_307_or_308_by_permanent_and_otherwise_the_status_or_308() {
    let mut given = redirect("/c", "/d", None);
    given.status = Some(301);
    let redirects = [
        redirect("/a", "/b", Some(false)),
        redirect("/e", "/f", Some(true)),
        given,
        redirect("/g", "/h", None),
    ];
    let routes = transformed(None, &redirects, &[]).routes;
    let statuses: Vec<u16> = routes.iter().filter_map(moved_to).map(|(_, _, status)| status).collect();
    assert_eq!(statuses, [307, 308, 301, 308]);
}

#[test]
fn a_redirects_parameters_become_the_groups_of_its_location() {
    let routes =
        transformed(None, &[redirect("/blog/:slug/:rest*", "/posts/:slug/:rest*", None)], &[]).routes;
    let (src, location, _) = routes.first().and_then(moved_to).unwrap_or_default();
    assert_eq!(location, "/posts/$1/$2");
    let pattern = PathPattern::parse("/blog/:slug/:rest*").map(|p| p.regex().to_owned()).unwrap_or_default();
    assert_eq!(src, pattern);
}

#[test]
fn rewrites_come_after_the_filesystem_and_name_unused_parameters_in_their_query() {
    let rewrites = [
        rewrite("/a/:id", "/b"),
        rewrite("/c/:id", "/d/:id"),
        rewrite("/e/:id/:x", "/f?id=:id"),
        rewrite("/g/(.*)", "/h/$1"),
    ];
    let routes = transformed(None, &[redirect("/old", "/new", None)], &rewrites).routes;
    assert!(routes.first().and_then(moved_to).is_some());
    assert_eq!(routes.get(1), Some(&OutputRoute::Phase("filesystem".to_owned())));
    let dests: Vec<&str> = routes.iter().filter_map(rewritten).map(|(_, dest)| dest).collect();
    assert_eq!(dests, ["/b?id=$1", "/d/$1", "/f?id=$1&x=$2", "/h/$1"]);
}

#[test]
fn a_source_path_to_regexp_refuses_leaves_out_its_list_and_every_list_after_it() {
    let redirects = [redirect("/ok", "/fine", None), redirect("/app/*", "/app", None)];
    let refused = transformed(Some(false), &redirects, &[rewrite("/x", "/y")]);
    assert_eq!(refused.routes.len(), 1, "only the trailing slash's route: {:?}", refused.routes);
    assert!(matches!(&refused.refused, Some(RefusedSource::Redirect(why)) if why.contains("/app/*")));

    let late =
        transformed(None, &[redirect("/ok", "/fine", None)], &[rewrite("/x", "/y"), rewrite("/+", "/z")]);
    assert_eq!(late.routes.len(), 1, "the redirect alone, with no filesystem phase: {:?}", late.routes);
    assert!(matches!(&late.refused, Some(RefusedSource::Rewrite(why)) if why.contains("`/+`")));
}

#[test]
fn takes_a_modifier_after_a_parameter_or_a_group_and_an_escaped_one() {
    for source in ["/a/:path*", "/a/:path+", "/a/:path?", "/a/(.*)?", "/a\\*", "/a/:id(\\d+)*"] {
        let routes = transformed(None, &[redirect(source, "/b", None)], &[]);
        assert_eq!(routes.refused, None, "{source}");
    }
}
