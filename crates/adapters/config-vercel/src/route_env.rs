//! A route's `env` (decision 0154): the names of the project's variables its destination, its headers or a
//! transform's arguments fill as `$NAME`. A name `$` cannot say (a letter or `_`, then letters, digits and `_`) is
//! left out with a warning, and stays as written where the route says it.

use serde_json::Value;
use weft_domain::DeploySpec;
use weft_domain::route_env::sayable;

/// The names `value` lists; `Err` when it is not a list of names.
pub(crate) fn names(value: Option<&Value>) -> Result<Vec<String>, &'static str> {
    let Some(value) = value else { return Ok(Vec::new()) };
    let items = value.as_array().ok_or("not a list of names")?;
    items.iter().map(|item| item.as_str().map(str::to_owned).ok_or("not a list of names")).collect()
}

/// `names` but those `$` cannot say, each named in a warning at `at` of `file`.
pub(crate) fn said(spec: &mut DeploySpec, file: &str, at: &str, names: Vec<String>) -> Vec<String> {
    let (kept, unsaid): (Vec<String>, Vec<String>) = names.into_iter().partition(|name| sayable(name));
    for name in unsaid {
        spec.warn(
            file,
            &format!("{at}.env"),
            &format!("`{name}` is not a name `$` can say, so it is never filled"),
        );
    }
    kept
}

/// The rewrites' and redirects' `env`, but the names `$` cannot say, each named in a warning.
pub(crate) fn rules_said(spec: &mut DeploySpec, file: &str) {
    let mut rewrites = std::mem::take(&mut spec.rewrites);
    for (i, rule) in rewrites.iter_mut().enumerate() {
        rule.env = said(spec, file, &format!("rewrites[{i}]"), std::mem::take(&mut rule.env));
    }
    spec.rewrites = rewrites;
    let mut redirects = std::mem::take(&mut spec.redirects);
    for (i, rule) in redirects.iter_mut().enumerate() {
        rule.env = said(spec, file, &format!("redirects[{i}]"), std::mem::take(&mut rule.env));
    }
    spec.redirects = redirects;
}
