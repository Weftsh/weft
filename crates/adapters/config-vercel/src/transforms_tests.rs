use weft_adapter_fakes::MemoryFiles;
use weft_domain::{BuildOutput, OutputOutcome, OutputRoute};
use weft_ports::ConfigSource;

use super::*;
use crate::BuildOutputApi;

fn output(routes: &str) -> (BuildOutput, Vec<(String, String)>) {
    let config = format!(r#"{{"version": 3, "routes": {routes}}}"#);
    let files = MemoryFiles::new(&[
        (".vercel/output/config.json", config.as_str()),
        (
            ".vercel/output/functions/blog/[slug].func/.vc-config.json",
            r#"{"runtime": "nodejs22.x", "handler": "i.js"}"#,
        ),
        (".vercel/output/functions/blog/[slug].func/i.js", "export default () => {}"),
    ]);
    let spec = BuildOutputApi.load(&files).unwrap().unwrap();
    let warnings = spec.warnings.iter().map(|w| (w.key.clone(), w.message.clone())).collect();
    (spec.output.unwrap(), warnings)
}

#[test]
fn reads_sveltekits_routes_and_takes_a_visitors_own_pathname_away() {
    // As SvelteKit's Vercel adapter 7.0.5 writes them for a page kept by ISR.
    let (output, warnings) = output(
        r#"[
            {"src": ".*", "continue": true, "transforms": [{"type": "request.query", "op": "delete", "target": {"key": "__pathname"}}]},
            {"src": "/_app/immutable/.+", "headers": {"cache-control": "public, immutable, max-age=31536000"}},
            {"handle": "filesystem"},
            {"src": "^(/blog/[^/]+?)$", "dest": "/blog/[slug]?__pathname=$1"}
        ]"#,
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    let resolution = output.compile().0.resolve("GET", "/blog/hello?__pathname=/blog/other", |_| false);
    assert_eq!(resolution.outcome, OutputOutcome::Function("blog/[slug]".to_owned()));
    assert_eq!(resolution.query.as_deref(), Some("__pathname=/blog/hello"));
}

/// What a transform was read as: its scope, op, key, args and fallback.
type Read = (TransformScope, TransformOp, Option<TransformKey>, Vec<String>, bool);

#[test]
fn reads_each_kind_of_key_and_args() {
    let (output, warnings) = output(
        r#"[{"src": ".*", "continue": true, "transforms": [
            {"type": "response.headers", "op": "append", "target": {"key": "Set-Cookie"}, "args": ["a=1", "b=2"]},
            {"type": "request.headers", "op": "delete", "target": {"key": {"pre": "x-debug-", "neq": "x-debug-keep"}}},
            {"type": "request.query", "op": "set", "target": {"key": {"eq": 2, "ninc": ["3"], "gte": 1.5}}, "args": "two"},
            {"type": "request.path", "op": "set", "args": "/inner/$1", "fallback": true}
        ]}]"#,
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    let Some(OutputRoute::Route(route)) = output.routes.first() else { panic!("one route") };
    let read: Vec<Read> =
        route.transforms.iter().map(|t| (t.scope, t.op, t.key.clone(), t.args.clone(), t.fallback)).collect();
    let tests = |tests: Vec<KeyTest>| Some(TransformKey::Where(tests));
    let strings = |items: &[&str]| items.iter().map(|item| (*item).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        read,
        [
            (
                TransformScope::ResponseHeaders,
                TransformOp::Append,
                Some(TransformKey::Named("Set-Cookie".to_owned())),
                strings(&["a=1", "b=2"]),
                false
            ),
            (
                TransformScope::RequestHeaders,
                TransformOp::Delete,
                tests(vec![KeyTest::Neq("x-debug-keep".to_owned()), KeyTest::Prefix("x-debug-".to_owned())]),
                Vec::new(),
                false
            ),
            (
                TransformScope::RequestQuery,
                TransformOp::Set,
                tests(vec![
                    KeyTest::Eq("2".to_owned()),
                    KeyTest::AtLeast("1.5".to_owned()),
                    KeyTest::NotIn(strings(&["3"]))
                ]),
                strings(&["two"]),
                false
            ),
            (TransformScope::RequestPath, TransformOp::Set, None, strings(&["/inner/$1"]), true),
        ]
    );
}

#[test]
fn leaves_out_a_transform_it_cannot_read_and_says_why_keeping_the_route() {
    let (output, warnings) = output(
        r#"[{"src": "^/(.*)$", "dest": "/blog/[slug]", "transforms": [
            {"type": "request.headers", "op": "set", "target": {"key": "x-key"}, "args": "$KEY", "env": "KEY"},
            {"type": "request.headers", "op": "delete", "target": {"key": {"re": "^x-"}}},
            {"type": "request.headers", "op": "set", "target": {"key": "not a name"}, "args": "1"},
            {"type": "request.query", "op": "append", "target": {"key": "q"}},
            {"type": "request.path", "op": "delete"},
            {"type": "request.cookies", "op": "set"},
            {"type": "response.headers", "op": "replace", "target": {"key": "x"}},
            {"type": "response.headers", "op": "delete"},
            {"type": "response.headers", "op": "delete", "target": {"key": {"like": "x"}}},
            {"type": "response.headers", "op": "delete", "target": {"key": {"pre": 1}}},
            {"type": "response.headers", "op": "delete", "target": {"key": "x-powered-by"}}
        ]}]"#,
    );
    let said: Vec<&str> = warnings.iter().map(|(key, _)| key.as_str()).collect();
    let expected: Vec<String> = (0..10).map(|i| format!("routes[0].transforms[{i}]")).collect();
    assert_eq!(said, expected.iter().map(String::as_str).collect::<Vec<_>>(), "{warnings:?}");
    assert!(warnings[0].1.contains("its env is not a list of names"), "{}", warnings[0].1);
    assert!(warnings[1].1.contains("regular expression"), "{}", warnings[1].1);
    let Some(OutputRoute::Route(route)) = output.routes.first() else { panic!("the route is kept") };
    assert_eq!(route.dest.as_deref(), Some("/blog/[slug]"));
    assert_eq!(route.transforms.len(), 1, "only what it read");
}

#[test]
fn says_transforms_that_are_not_a_list() {
    let (_, warnings) = output(r#"[{"src": ".*", "transforms": {"type": "request.query"}}]"#);
    assert_eq!(
        warnings,
        [("routes[0].transforms".to_owned(), "not a list: the route is followed without it".to_owned())]
    );
}

#[test]
fn reads_the_variables_a_transform_fills_and_says_a_name_it_cannot_fill() {
    let (output, warnings) = output(
        r#"[{"src": "^/(.*)$", "dest": "/blog/[slug]", "transforms": [
            {"type": "request.headers", "op": "set", "target": {"key": "x-key"}, "args": "$KEY", "env": ["KEY", "MY-KEY"]}
        ]}]"#,
    );
    let Some(OutputRoute::Route(route)) = output.routes.first() else { panic!("the route is kept") };
    assert_eq!(route.transforms[0].env, ["KEY"]);
    assert_eq!(
        warnings,
        [(
            "routes[0].transforms[0].env".to_owned(),
            "`MY-KEY` is not a name `$` can say, so it is never filled".to_owned()
        )]
    );
}
