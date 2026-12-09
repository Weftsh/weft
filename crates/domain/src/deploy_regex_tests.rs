use super::*;

fn refused(pattern: &str) -> String {
    match compile(pattern) {
        Err(Refused::NotJavaScript(what)) => what.to_owned(),
        Err(Refused::Unreadable(error)) => panic!("{pattern}: read as unreadable: {error}"),
        Ok(_) => panic!("{pattern}: compiled"),
    }
}

#[test]
fn refuses_what_oniguruma_and_pcre_have_and_javascript_does_not() {
    assert_eq!(refused("(a)(?(1)b|c)"), "a conditional");
    assert_eq!(refused("(?<n>a)?(?(<n>)b|c)"), "a conditional");
    assert_eq!(refused("(a)\\g<1>"), "a subroutine call");
    assert_eq!(refused("a(?P>0)?"), "a subroutine call");
    assert_eq!(refused("(?<n>a)(?P>n)"), "a subroutine call");
    assert_eq!(refused("(?(DEFINE)(?<d>\\d))x"), "a subroutine call");
    assert_eq!(refused("a(*FAIL)|b"), "a backtracking control verb");
    assert_eq!(refused("(?~abc)"), "the absent operator");
    assert_eq!(refused("a\\Kb"), "`\\K`");
    assert_eq!(refused("\\Ga"), "`\\G`");
}

#[test]
fn says_what_a_pattern_uses_in_the_words_a_deploy_shows() {
    let refused = compile("(a)(?(1)b|c)").err().map(|why| why.to_string());
    assert_eq!(
        refused.as_deref(),
        Some("it uses a conditional, which JavaScript's regular expressions do not have")
    );
    assert!(matches!(compile("(?<open"), Err(Refused::Unreadable(_))));
}

#[test]
fn compiles_what_javascript_has() {
    for pattern in [
        "^/((?!_next/static|_next/image|favicon.ico).*)$",
        "^/(?<=/)(?<id>\\d+)$",
        "^(?<a>\\w)\\k<a>$",
        "^(\\w)\\1$",
        "^(?:a|b)(?>c)$",
        "^/blog/(?<slug>[^/]+?)(?:/)?$",
        "^[\\s\\S]*$",
    ] {
        assert!(compile(pattern).is_ok(), "{pattern}");
    }
    let regex = compile("^/((?!api/).*)$").ok();
    assert_eq!(regex.as_ref().and_then(|regex| regex.is_match("/about").ok()), Some(true));
    assert_eq!(regex.as_ref().and_then(|regex| regex.is_match("/api/users").ok()), Some(false));
}
