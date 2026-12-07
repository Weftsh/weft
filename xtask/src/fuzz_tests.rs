use super::*;

fn all() -> Vec<String> {
    ["proxy_header", "query", "url_path"].map(str::to_owned).to_vec()
}

fn args(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

#[test]
fn runs_every_target_for_five_minutes_when_nothing_is_named() {
    assert_eq!(choose(&[], &all()).unwrap(), (300, all()));
}

#[test]
fn runs_only_the_targets_named_for_the_time_given() {
    let (seconds, chosen) = choose(&args(&["--time", "60", "query", "url_path"]), &all()).unwrap();
    assert_eq!((seconds, chosen), (60, args(&["query", "url_path"])));
}

#[test]
fn refuses_a_target_that_does_not_exist_and_a_time_that_is_not_a_number() {
    let unknown = choose(&args(&["proxy"]), &all()).unwrap_err().to_string();
    assert!(
        unknown.contains("no fuzz target proxy") && unknown.contains("proxy_header, query, url_path"),
        "{unknown}"
    );
    assert!(choose(&args(&["--time", "soon"]), &all()).is_err());
    assert!(choose(&args(&["--time"]), &all()).is_err());
}

#[test]
fn finds_a_target_for_every_fuzzer_in_the_shell() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let found = targets(&root).unwrap();
    assert!(
        found.contains(&"url_path".to_owned()) && found.contains(&"upload_archive".to_owned()),
        "{found:?}"
    );
}
