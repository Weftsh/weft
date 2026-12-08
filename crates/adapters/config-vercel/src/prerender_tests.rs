use weft_adapter_fakes::MemoryFiles;
use weft_domain::{DeploySpec, Prerender};
use weft_ports::ConfigSource;

use crate::BuildOutputApi;

const TOKEN: &str = "a-bypass-token-of-at-least-32-characters";

/// A build output with one function, `blog/[slug]`, and its prerender config.
fn load(config: &str, more: &[(&str, &str)]) -> (DeploySpec, Option<Prerender>) {
    let mut files = vec![
        (".vercel/output/config.json", r#"{"version": 3}"#),
        (
            ".vercel/output/functions/blog/[slug].func/.vc-config.json",
            r#"{"runtime": "nodejs20.x", "handler": "i.js"}"#,
        ),
        (".vercel/output/functions/blog/[slug].func/i.js", "export default () => 'hi'"),
        (".vercel/output/functions/blog/[slug].prerender-config.json", config),
    ];
    files.extend_from_slice(more);
    let spec = BuildOutputApi.load(&MemoryFiles::new(&files)).unwrap().unwrap();
    let prerender = spec.output.as_ref().and_then(|output| output.prerenders.get("blog/[slug]")).cloned();
    (spec, prerender)
}

/// What the deploy says of the config, past the warning every prerendered function has until the router keeps its
/// answers.
fn warnings(spec: &DeploySpec) -> Vec<String> {
    let said = spec.warnings.iter().filter(|w| !w.message.starts_with("not cached yet"));
    said.map(|w| format!("{}: {}", w.key, w.message)).collect()
}

#[test]
fn reads_what_the_vercel_cli_writes_nulls_and_a_fallback_object_included() {
    let config = format!(
        r#"{{"expiration": 60, "staleExpiration": null, "group": 3, "bypassToken": "{TOKEN}",
            "fallback": {{"type": "FileFsRef", "mode": 33188, "fsPath": "[slug].prerender-fallback.html"}},
            "allowQuery": ["page"], "passQuery": true, "allowHeader": ["x-tenant"],
            "initialHeaders": {{"content-type": "text/html"}}, "initialStatus": 200,
            "experimentalBypassFor": null, "chain": null, "experimentalStreamingLambdaPath": null,
            "partialFallback": null, "onMiss": null, "initialMetadata": null, "sourcePath": null}}"#
    );
    let fallback = (".vercel/output/functions/blog/[slug].prerender-fallback.html", "<h1>Soon</h1>");
    let (spec, prerender) = load(&config, &[fallback]);
    assert_eq!(warnings(&spec), Vec::<String>::new(), "nulls are fields left unset");
    let prerender = prerender.expect("the function is cached");
    assert_eq!(prerender.expiration, Some(60));
    assert_eq!(prerender.stale_expiration, None);
    assert_eq!(prerender.group, Some(3));
    assert_eq!(prerender.fallback.as_deref(), Some("blog/[slug].prerender-fallback.html"));
    assert_eq!(prerender.allow_query, Some(vec!["page".to_owned()]));
    assert!(prerender.pass_query);
    assert_eq!(prerender.allow_header, Some(vec!["x-tenant".to_owned()]));
    assert_eq!(prerender.initial_headers, [("content-type".to_owned(), "text/html".to_owned())]);
    assert_eq!(prerender.initial_status, Some(200));
    assert_eq!(
        spec.output.unwrap().functions,
        ["blog/[slug]"],
        "the config and its fallback are no functions"
    );
}

#[test]
fn keeps_only_the_bypass_tokens_digest() {
    let (spec, prerender) = load(&format!(r#"{{"expiration": 60, "bypassToken": "{TOKEN}"}}"#), &[]);
    let digest = prerender.unwrap().bypass_digest.expect("a digest");
    assert_eq!(digest.len(), 64);
    assert_ne!(digest, TOKEN);
    let kept = serde_json::to_string(&spec).unwrap();
    assert!(!kept.contains(TOKEN), "the token is never kept in the deploy spec");
    assert!(!format!("{spec:?}").contains(TOKEN));
}

#[test]
fn reads_gatsbys_deferred_page_as_a_group_that_expires() {
    let (spec, prerender) = load(r#"{"group": 1, "expiration": 600}"#, &[]);
    assert_eq!(warnings(&spec), Vec::<String>::new());
    let prerender = prerender.unwrap();
    assert_eq!((prerender.expiration, prerender.group), (Some(600), Some(1)));
    assert_eq!((prerender.allow_query, prerender.fallback, prerender.bypass_digest), (None, None, None));
}

#[test]
fn keeps_an_answer_with_no_expiration_until_the_next_deploy() {
    let (spec, prerender) = load(r#"{"expiration": false, "fallback": "[slug].html"}"#, &[]);
    assert_eq!(prerender.unwrap().expiration, None);
    let said = warnings(&spec);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("fallback [slug].html is not there"), "{said:?}");
}

#[test]
fn reads_a_fallback_named_by_its_file() {
    let fallback = (".vercel/output/functions/blog/[slug].html", "<h1>Soon</h1>");
    let (_, prerender) = load(r#"{"expiration": 10, "fallback": "[slug].html"}"#, &[fallback]);
    assert_eq!(prerender.unwrap().fallback.as_deref(), Some("blog/[slug].html"));
}

#[test]
fn refuses_a_fallback_outside_the_configs_folder() {
    let secret = (".vercel/output/functions/secret.html", "no");
    for named in ["../secret.html", "/etc/passwd", "./[slug].html", "a//b.html", "..\\\\secret.html", ""] {
        let (spec, prerender) = load(&format!(r#"{{"expiration": 10, "fallback": "{named}"}}"#), &[secret]);
        assert_eq!(prerender.unwrap().fallback, None, "{named}");
        assert!(warnings(&spec).iter().any(|w| w.contains("not a file beside it")), "{named}");
    }
}

#[test]
fn refuses_a_bypass_token_vercel_would_refuse() {
    let (spec, prerender) = load(r#"{"expiration": 10, "bypassToken": "short"}"#, &[]);
    assert_eq!(prerender.unwrap().bypass_digest, None);
    assert!(warnings(&spec).iter().any(|w| w.contains("shorter than 32 characters")));
}

#[test]
fn names_each_field_it_does_not_apply() {
    let config = r#"{"expiration": 10, "experimentalBypassFor": [{"type": "header", "key": "x"}],
        "chain": {"outputPath": "x", "headers": {}}, "partialFallback": true, "onMiss": "async"}"#;
    let (spec, prerender) = load(config, &[]);
    assert!(prerender.is_some(), "still cached by what it can read");
    let said = warnings(&spec).join("\n");
    for key in ["experimentalBypassFor", "chain", "partialFallback", "onMiss"] {
        assert!(said.contains(&format!("{key} is not applied")), "{key}: {said}");
    }
    assert!(said.contains("functions/blog/[slug].prerender-config.json"), "{said}");
}

#[test]
fn says_what_it_cannot_read_and_caches_by_the_rest() {
    let (spec, prerender) = load(r#"{"expiration": "soon", "allowQuery": "page", "group": 0}"#, &[]);
    let prerender = prerender.unwrap();
    assert_eq!((prerender.expiration, prerender.group), (None, None));
    assert_eq!(prerender.allow_query, Some(Vec::new()), "a list it cannot read keys by no query at all");
    let said = warnings(&spec).join("\n");
    assert!(said.contains("neither a number of seconds nor false"), "{said}");
    assert!(said.contains("allowQuery is not a list"), "{said}");
    let (spec, prerender) = load("[1]", &[]);
    assert!(prerender.is_none());
    assert!(warnings(&spec).join("\n").contains("not a JSON object: the function runs on every request"));
}
