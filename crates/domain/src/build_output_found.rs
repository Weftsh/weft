//! The filesystem step of a build output's routes: what answers a path from the build itself, as Vercel's
//! filesystem step finds it. A file under `static/` comes first: the one an override serves there, the file itself,
//! or its `index.html`. Then a function by the same names (decision 0147): `functions/api/hello.func` answers
//! `/api/hello` with no route to it, and `functions/about/index.html.func`, as Gatsby's builder writes a page it
//! renders on request, answers `/about/`.

use super::{Matched, OutputOutcome, OutputResolution, OutputRoutes, Phase, Walk};

impl OutputRoutes {
    /// A file found: with the headers and transforms of the `hit` routes that match its path.
    pub(super) fn hit(&self, found: OutputOutcome, method: &str, mut walk: Walk) -> OutputResolution {
        let hits = self.routes.iter().filter(|r| r.phase == Phase::Hit && r.allows(method));
        for route in hits {
            let captures = match route.matched(&walk.current, &walk.changes) {
                Matched::No => continue,
                Matched::Captured(captures) => Some(captures),
                Matched::Everything => None,
            };
            walk.headers.extend(super::filled_headers(route, captures.as_ref()));
            walk.changes.transform(super::fill::filled_transforms(route, captures.as_ref()));
        }
        walk.resolved(found)
    }

    /// What answers `path` from the build: a file under `static/`, or else a function. A file an override moves
    /// is not served at its own path. A trailing slash is not part of the path here, as on Vercel: SvelteKit
    /// rewrites `/about` to `/about/` for its `about` override to be found.
    pub(super) fn found(&self, path: &str, exists: &impl Fn(&str) -> bool) -> Option<OutputOutcome> {
        let wanted = path.trim_matches('/');
        let overridden = self.overrides.iter().find(|o| o.path.as_deref() == Some(wanted));
        if let Some(file) = overridden.map(|o| format!("/{}", o.file)).filter(|file| exists(file)) {
            return Some(OutputOutcome::Static(file));
        }
        let moved = |file: &str| {
            let file = file.trim_start_matches('/');
            self.overrides.iter().any(|o| o.file == file && o.path.is_some())
        };
        let index = format!("{}/index.html", path.trim_end_matches('/'));
        let file = [path.to_owned(), index].into_iter().find(|file| exists(file) && !moved(file));
        file.map(OutputOutcome::Static).or_else(|| self.function_at(wanted))
    }

    /// The function at `wanted` (a path with no slash at either end), or at its `index.html`.
    fn function_at(&self, wanted: &str) -> Option<OutputOutcome> {
        let index = if wanted.is_empty() { "index.html".to_owned() } else { format!("{wanted}/index.html") };
        [wanted.to_owned(), index]
            .into_iter()
            .find(|name| !name.is_empty() && self.functions.contains(name))
            .map(OutputOutcome::Function)
    }

    /// The content type an override gives `file` (a path under `static/`).
    pub fn content_type(&self, file: &str) -> Option<&str> {
        let file = file.trim_start_matches('/');
        self.overrides.iter().find(|o| o.file == file).and_then(|o| o.content_type.as_deref())
    }
}

#[cfg(test)]
#[path = "build_output_found_tests.rs"]
mod tests;
