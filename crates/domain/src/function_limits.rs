//! vercel.json's `functions` rules applied to a build's functions (decision 0067). A rule names functions by
//! the files they were built from, in Vercel's globs (`api/*.js`, `app/api/**/*`); a build output names them by
//! the paths they answer (`api/hello`). A function takes the time limit (`maxDuration`) of the first rule that
//! names it, over what its own `.vc-config.json` says, and the function host answers 504 once it runs past it. The first
//! that sets `supportsCancellation` says whether it stops as soon as its visitor leaves (decision 0023), and the first
//! that sets `maxBodySize` how much a request to it may carry (decision 0233).

use std::collections::{BTreeMap, BTreeSet};

use crate::build_output::BuildOutput;
use crate::deploy_spec::FunctionRule;
use crate::glob::glob_matches;

/// The folders a framework's function names leave out of the files they were built from, outermost first.
const SOURCE_FOLDERS: [&str; 3] = ["src/", "app/", "pages/"];
/// The files Next.js writes a route in, which its function is named without.
const ROUTE_FILES: [&str; 2] = ["/route", "/page"];

impl FunctionRule {
    /// Whether this rule's file pattern names the function at `name`: the pattern without its extension, with or
    /// without the source folders and route file a framework's function names leave out, and `**/` matching no
    /// folder as well as any, as in Vercel's globs.
    pub fn names(&self, name: &str) -> bool {
        candidates(&self.pattern)
            .iter()
            .any(|pattern| glob_matches(pattern, name) || glob_matches(&pattern.replace("**/", ""), name))
    }
}

/// The ways `pattern` can name a function: `app/api/**/*.ts` is `app/api/**/*` or `api/**/*`.
fn candidates(pattern: &str) -> Vec<String> {
    let stem = without_extension(pattern.trim_start_matches("./"));
    let mut found = vec![stem.to_owned()];
    let mut rest = stem;
    while let Some(inner) = SOURCE_FOLDERS.iter().find_map(|folder| rest.strip_prefix(folder)) {
        rest = inner;
        found.push(rest.to_owned());
    }
    let routes: Vec<String> = found
        .iter()
        .filter_map(|candidate| ROUTE_FILES.iter().find_map(|file| candidate.strip_suffix(file)))
        .map(str::to_owned)
        .collect();
    found.extend(routes);
    found
}

/// The pattern without its last part's extension: `api/*.js` is `api/*`, `api/**/*.{js,ts}` is `api/**/*`.
fn without_extension(pattern: &str) -> &str {
    let last = pattern.rfind('/').map_or(0, |slash| slash + 1);
    match pattern.get(last..).and_then(|name| name.rfind('.')) {
        Some(dot) if dot > 0 => pattern.get(..last + dot).unwrap_or(pattern),
        _ => pattern,
    }
}

/// Gives each of the functions `named` the time limit of the first rule that names it and sets one, and, the same way,
/// whether it stops as soon as its visitor leaves and how much a request to it may carry, over what each already has.
/// Returns the patterns that name none of them.
fn apply(
    rules: &[FunctionRule],
    named: &[&String],
    time_limits: &mut BTreeMap<String, u64>,
    cancels: &mut BTreeSet<String>,
    body_limits: &mut BTreeMap<String, u64>,
) -> Vec<String> {
    for &function in named {
        let naming = || rules.iter().filter(|rule| rule.names(function));
        if let Some(limit) = naming().find_map(|rule| rule.timeout) {
            time_limits.insert(function.clone(), limit.as_secs());
        }
        if let Some(stops) = naming().find_map(|rule| rule.cancels) {
            cancels.remove(function);
            if stops {
                cancels.insert(function.clone());
            }
        }
        if let Some(most) = naming().find_map(|rule| rule.most_body) {
            body_limits.insert(function.clone(), most);
        }
    }
    let unnamed = |rule: &&FunctionRule| !named.iter().any(|function| rule.names(function));
    rules.iter().filter(unnamed).map(|rule| rule.pattern.clone()).collect()
}

impl BuildOutput {
    /// Holds each of this build's functions to what the rules say, over its own `.vc-config.json`. Returns the patterns
    /// that name none of its functions, for the deploy to warn about.
    pub fn apply_function_rules(&mut self, rules: &[FunctionRule]) -> Vec<String> {
        let named: Vec<&String> = self.functions.iter().collect();
        apply(rules, &named, &mut self.time_limits, &mut self.cancels, &mut self.body_limits)
    }
}

impl crate::api_functions::ApiFunctions {
    /// Holds each function in `api/` to what the rules say. Returns the patterns that name none of them, for the deploy
    /// to warn about.
    pub fn apply_function_rules(&mut self, rules: &[FunctionRule]) -> Vec<String> {
        let named: Vec<&String> = self.functions.iter().map(|function| &function.name).collect();
        apply(rules, &named, &mut self.time_limits, &mut self.cancels, &mut self.body_limits)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn rule(pattern: &str, seconds: Option<u64>) -> FunctionRule {
        FunctionRule {
            pattern: pattern.to_owned(),
            timeout: seconds.map(Duration::from_secs),
            ..FunctionRule::default()
        }
    }

    #[test]
    fn names_a_function_by_the_files_vercel_users_write_for_it() {
        let names = |pattern: &str, name: &str| rule(pattern, None).names(name);
        assert!(names("api/*.js", "api/hello"));
        assert!(names("api/hello.ts", "api/hello"));
        assert!(names("api/**/*.ts", "api/hello"), "`**/` matches no folder too");
        assert!(names("api/**/*.ts", "api/v1/users"));
        assert!(names("app/api/**/*", "api/slow"), "Next.js's app folder");
        assert!(names("src/app/api/slow/route.ts", "api/slow"), "a route file, under src");
        assert!(names("pages/api/*.js", "api/hello"));
        assert!(names("./api/*.js", "api/hello"));
        assert!(!names("api/*.js", "api/v1/users"), "`*` stays within a folder");
        assert!(!names("api/*.js", "index"));
        assert!(!names("other/*.js", "api/hello"));
    }

    #[test]
    fn gives_each_function_the_first_limit_that_names_it_over_its_own() {
        let functions = vec!["api/slow".to_owned(), "api/fast".to_owned(), "index".to_owned()];
        let mut output = BuildOutput { functions, ..BuildOutput::default() };
        output.time_limits.insert("index".to_owned(), 15);
        output.time_limits.insert("api/fast".to_owned(), 5);
        let rules = [rule("api/slow.js", Some(60)), rule("api/*.js", None), rule("api/**/*", Some(10))];
        assert!(output.apply_function_rules(&rules).is_empty());
        let limits: Vec<(&str, u64)> = output.time_limits.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        assert_eq!(limits, [("api/fast", 10), ("api/slow", 60), ("index", 15)]);
    }

    #[test]
    fn a_function_stops_with_its_visitor_where_the_first_rule_that_says_so_or_its_own_config_does() {
        let functions = vec!["api/ai".to_owned(), "api/save".to_owned(), "index".to_owned()];
        let mut output = BuildOutput { functions, ..BuildOutput::default() };
        output.cancels = BTreeSet::from(["api/save".to_owned(), "index".to_owned()]);
        let says = |pattern, cancels| FunctionRule { cancels: Some(cancels), ..rule(pattern, None) };
        let rules = [rule("api/*.js", Some(9)), says("api/save.js", false), says("api/*.js", true)];
        assert!(output.apply_function_rules(&rules).is_empty());
        assert_eq!(output.cancels, BTreeSet::from(["api/ai".to_owned(), "index".to_owned()]));
    }

    #[test]
    fn says_how_much_a_request_to_a_function_may_carry_only_where_a_rule_does() {
        let takes = |pattern, most| FunctionRule { most_body: Some(most), ..rule(pattern, None) };
        let rules = [rule("api/*.js", Some(5)), takes("api/upload.js", 50), takes("api/up*.js", 9)];
        let functions = vec!["api/upload".to_owned(), "api/upset".to_owned(), "index".to_owned()];
        let mut output = BuildOutput { functions, ..BuildOutput::default() };
        assert!(output.apply_function_rules(&rules).is_empty());
        let said = BTreeMap::from([("api/upload".to_owned(), 50), ("api/upset".to_owned(), 9)]);
        assert_eq!(output.body_limits, said, "the first rule that says one");
    }

    #[test]
    fn says_which_patterns_name_none_of_the_functions() {
        let mut output = BuildOutput { functions: vec!["api/hello".to_owned()], ..BuildOutput::default() };
        let left = output.apply_function_rules(&[rule("api/*.js", Some(30)), rule("lib/*.go", Some(30))]);
        assert_eq!(left, ["lib/*.go"]);
    }

    #[test]
    fn gives_a_function_in_api_the_limit_of_the_rule_that_names_its_file() {
        let files = ["api/slow.ts".to_owned(), "api/fast.js".to_owned()];
        let found = crate::api_functions::find(&files).ok().flatten();
        let mut api = found.map(|found| found.api).unwrap_or_default();
        let left = api.apply_function_rules(&[rule("api/slow.ts", Some(60)), rule("lib/*.go", Some(5))]);
        assert_eq!(api.time_limits.into_iter().collect::<Vec<_>>(), [("api/slow".to_owned(), 60)]);
        assert_eq!(left, ["lib/*.go"]);
    }
}
