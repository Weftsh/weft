use weft_adapter_fakes::MemoryFiles;
use weft_domain::{
    BuildOutput, ConditionField, ConditionValue, KeyTest, OutputCondition, OutputRoute, RouteEntry,
};
use weft_ports::ConfigSource;

use crate::BuildOutputApi;

fn output(routes: &str) -> (BuildOutput, Vec<(String, String)>) {
    let config = format!(r#"{{"version": 3, "routes": {routes}}}"#);
    let files = MemoryFiles::new(&[(".vercel/output/config.json", config.as_str())]);
    let spec = BuildOutputApi.load(&files).unwrap().unwrap();
    let warnings = spec.warnings.iter().map(|w| (w.key.clone(), w.message.clone())).collect();
    (spec.output.unwrap(), warnings)
}

fn conditions(output: &BuildOutput) -> Vec<(Vec<OutputCondition>, Vec<OutputCondition>)> {
    let routes = output.routes.iter().filter_map(|route| match route {
        OutputRoute::Route(entry) => Some((entry.has.clone(), entry.missing.clone())),
        OutputRoute::Phase(_) => None,
    });
    routes.collect()
}

fn condition(field: ConditionField, key: Option<&str>, value: Option<ConditionValue>) -> OutputCondition {
    OutputCondition { field, key: key.map(str::to_owned), value }
}

#[test]
fn reads_each_part_of_a_request_a_route_can_ask_for() {
    let (output, warnings) = output(
        r#"[
            {"src": "/(.*)", "dest": "/$1.rsc", "has": [{"type": "header", "key": "rsc"}], "missing": [{"type": "cookie", "key": "__prerender_bypass"}]},
            {"src": "/(.*)", "dest": "/sites/$site/$1", "has": [{"type": "host", "value": "(?<site>[a-z]+)\\.example\\.com"}]},
            {"src": "/api", "dest": "/api-$major", "has": [{"type": "query", "key": "v", "value": {"pre": "v", "re": "v(?<major>[0-9]+)", "ninc": ["v0"]}}]}
        ]"#,
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    let pattern = |text: &str| Some(ConditionValue::Pattern(text.to_owned()));
    let tests = vec![KeyTest::NotIn(vec!["v0".to_owned()]), KeyTest::Prefix("v".to_owned())];
    let versions = Some(ConditionValue::Where { tests, pattern: Some("v(?<major>[0-9]+)".to_owned()) });
    assert_eq!(
        conditions(&output),
        [
            (
                vec![condition(ConditionField::Header, Some("rsc"), None)],
                vec![condition(ConditionField::Cookie, Some("__prerender_bypass"), None)]
            ),
            (vec![condition(ConditionField::Host, None, pattern(r"(?<site>[a-z]+)\.example\.com"))], vec![]),
            (vec![condition(ConditionField::Query, Some("v"), versions)], vec![]),
        ]
    );
}

#[test]
fn leaves_out_a_route_whose_condition_it_cannot_read_but_never_its_middleware() {
    let (output, warnings) = output(
        r#"[
            {"src": "/a", "dest": "/x", "has": [{"type": "header"}]},
            {"src": "/b", "dest": "/x", "has": [{"type": "body", "key": "k"}]},
            {"src": "/c", "dest": "/x", "missing": [{"type": "host"}]},
            {"src": "/d", "dest": "/x", "has": [{"type": "query", "key": "k", "value": {"between": [1, 2]}}]},
            {"src": "/e", "dest": "/x", "has": {"type": "header", "key": "k"}},
            {"src": "/.*", "middlewarePath": "_middleware", "continue": true,
             "has": [{"type": "cookie", "key": "k", "value": 7}, {"type": "header", "key": "x-beta"}]},
            {"src": "/kept", "dest": "/x", "has": [{"type": "cookie", "key": "k", "value": {"eq": 7}}]}
        ]"#,
    );
    let said: Vec<(&str, &str)> = warnings.iter().map(|(k, m)| (k.as_str(), m.as_str())).collect();
    assert_eq!(
        said,
        [
            ("routes[0].has[0]", "it has no key: the route is left out"),
            (
                "routes[1].has[0]",
                "its type is not one of host, header, cookie or query: the route is left out"
            ),
            ("routes[2].missing[0]", "it names the host with no value: the route is left out"),
            (
                "routes[3].has[0]",
                "its value has a test Vercel does not name, `between`: the route is left out"
            ),
            ("routes[4].has", "not a list: the route is left out"),
            ("routes[5].has[0]", "its value is neither a pattern nor tests: the middleware runs without it"),
        ]
    );
    let kept: Vec<&RouteEntry> = output
        .routes
        .iter()
        .filter_map(|route| match route {
            OutputRoute::Route(entry) => Some(entry),
            OutputRoute::Phase(_) => None,
        })
        .collect();
    let srcs: Vec<&str> = kept.iter().map(|entry| entry.src.as_str()).collect();
    assert_eq!(srcs, ["/.*", "/kept"]);
    let beta = OutputCondition { field: ConditionField::Header, key: Some("x-beta".to_owned()), value: None };
    assert_eq!(kept[0].has, [beta], "the middleware keeps the conditions that can be read");
}
