use super::*;
use crate::build_output::{BuildOutput, OutputOutcome, OutputRoutes};
use crate::vercel_routes::RefusedSource;

fn redirect(from: &str, to: &str, is_permanent: Option<bool>, status_code: Option<u16>) -> GatsbyRedirect {
    GatsbyRedirect { from_path: from.to_owned(), to_path: to.to_owned(), is_permanent, status_code }
}

/// The routes Weft writes for `routing`, over a build whose functions are `functions`.
fn compiled(routing: &GatsbyRouting, functions: &[&str]) -> OutputRoutes {
    let functions = functions.iter().map(|name| (*name).to_owned()).collect();
    let routes = routing.routes().routes;
    let (compiled, skipped) = BuildOutput { routes, functions, ..BuildOutput::default() }.compile();
    assert!(skipped.is_empty(), "{skipped:?}");
    compiled
}

#[test]
fn reads_what_weft_s_hook_writes() {
    let written = r#"{"trailingSlash":"always","pathPrefix":"","redirects":[
        {"fromPath":"/old","toPath":"/new","isPermanent":true,"ignoreCase":false,"redirectInBrowser":false}]}"#;
    let routing: GatsbyRouting = serde_json::from_str(written).unwrap_or_default();
    assert_eq!(routing.trailing_slash.as_deref(), Some("always"));
    assert_eq!(routing.redirects, [redirect("/old", "/new", Some(true), None)]);
}

#[test]
fn redirects_and_rewrites_as_gatsby_asked() {
    let routing = GatsbyRouting {
        redirects: vec![
            redirect("/old", "/new", Some(false), None),
            redirect("/forever", "/here", Some(true), Some(301)),
            redirect("/shown/:slug", "/blog/:slug", None, Some(200)),
        ],
        ..GatsbyRouting::default()
    };
    let routes = compiled(&routing, &["blog/index.html"]);
    let at = |path: &str| routes.resolve("GET", path, |file| file == "/blog/one/index.html").outcome;
    assert_eq!(at("/old"), OutputOutcome::Redirect { location: "/new".to_owned(), status: 307 });
    assert_eq!(at("/forever"), OutputOutcome::Redirect { location: "/here".to_owned(), status: 308 });
    assert_eq!(at("/shown/one"), OutputOutcome::Static("/blog/one/index.html".to_owned()));
}

#[test]
fn adds_or_drops_the_trailing_slash_as_gatsby_config_says() {
    let always = GatsbyRouting { trailing_slash: Some("always".to_owned()), ..GatsbyRouting::default() };
    let outcome = compiled(&always, &[]).resolve("GET", "/about", |_| false).outcome;
    assert_eq!(outcome, OutputOutcome::Redirect { location: "/about/".to_owned(), status: 308 });
    let never = GatsbyRouting { trailing_slash: Some("never".to_owned()), ..GatsbyRouting::default() };
    let outcome = compiled(&never, &[]).resolve("GET", "/about/", |_| false).outcome;
    assert_eq!(outcome, OutputOutcome::Redirect { location: "/about".to_owned(), status: 308 });
    let ignore = GatsbyRouting { trailing_slash: Some("ignore".to_owned()), ..GatsbyRouting::default() };
    let outcome = compiled(&ignore, &[]).resolve("GET", "/about", |file| file == "/about/index.html").outcome;
    assert_eq!(outcome, OutputOutcome::Static("/about/index.html".to_owned()));
}

#[test]
fn answers_a_miss_with_the_404_page_under_the_prefix_and_leaves_api_alone() {
    let routing = GatsbyRouting { path_prefix: Some("/blog".to_owned()), ..GatsbyRouting::default() };
    let routes = compiled(&routing, &["api/blog/hello"]);
    let both = |file: &str| file == "/blog/404.html" || file == "/404.html";
    let page = |file: &str| OutputOutcome::ErrorPage { file: file.to_owned(), status: 404 };
    assert_eq!(routes.resolve("GET", "/blog/missing", both).outcome, page("/blog/404.html"));
    // Only the first error route that matches counts, as in Vercel's routing: the page it names, or nothing.
    assert_eq!(routes.resolve("GET", "/missing", both).outcome, page("/blog/404.html"));
    assert_eq!(
        routes.resolve("GET", "/missing", |file| file == "/404.html").outcome,
        OutputOutcome::NotFound
    );
    let unprefixed = compiled(&GatsbyRouting::default(), &[]);
    assert_eq!(unprefixed.resolve("GET", "/missing", |file| file == "/404.html").outcome, page("/404.html"));
    assert_eq!(routes.resolve("GET", "/api/missing", both).outcome, OutputOutcome::NotFound);
    let function = OutputOutcome::Function("api/blog/hello".to_owned());
    assert_eq!(routes.resolve("GET", "/api/blog/hello", both).outcome, function);
}

#[test]
fn keeps_the_trailing_slash_and_leaves_out_the_redirects_after_one_vercel_refuses() {
    let routing = GatsbyRouting {
        trailing_slash: Some("never".to_owned()),
        redirects: vec![redirect("/fine", "/ok", None, None), redirect("/app/*", "/app", None, None)],
        ..GatsbyRouting::default()
    };
    let out = routing.routes();
    assert!(matches!(&out.refused, Some(RefusedSource::Redirect(why)) if why.contains("/app/*")));
    let routes = compiled(&routing, &[]);
    assert_eq!(routes.resolve("GET", "/fine", |_| false).outcome, OutputOutcome::NotFound);
    let outcome = routes.resolve("GET", "/x/", |_| false).outcome;
    assert_eq!(outcome, OutputOutcome::Redirect { location: "/x".to_owned(), status: 308 });
}
