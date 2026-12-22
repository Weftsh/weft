//! The filesystem step of a build output's routes: what answers a path from the build itself, as Vercel's
//! filesystem step finds it. A file under `static/` comes first: the one an override serves there, the file itself,
//! or its `index.html`. Then a function by the same names (decision 0147): `functions/api/hello.func` answers
//! `/api/hello` with no route to it, and `functions/about/index.html.func`, as Gatsby's builder writes a page it
//! renders on request, answers `/about/`.

use super::{FileOverride, Matched, OutputOutcome, OutputResolution, OutputRoutes, Phase, Walk};
use crate::CanonicalPath;

/// One of `overrides`, its file and the path it is served at in the spelling requests are read in.
pub(super) struct Overridden {
    file: CanonicalPath,
    path: Option<CanonicalPath>,
    content_type: Option<String>,
}

impl Overridden {
    pub(super) fn of(named: &FileOverride) -> Self {
        let path = named.path.as_deref().map(CanonicalPath::of);
        Self { file: CanonicalPath::of(&named.file), path, content_type: named.content_type.clone() }
    }
}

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
    pub(super) fn found(
        &self,
        path: &CanonicalPath,
        exists: &impl Fn(&str) -> bool,
    ) -> Option<OutputOutcome> {
        let (asked, bare) = (path.as_str(), bare(path.as_str()));
        let overridden =
            self.overrides.iter().find(|o| o.path.as_ref().is_some_and(|p| self::bare(p.as_str()) == bare));
        if let Some(file) = overridden.map(|o| o.file.as_str()).filter(|file| exists(file)) {
            return Some(OutputOutcome::Static(file.to_owned()));
        }
        let moved = |file: &str| self.overrides.iter().any(|o| o.file.as_str() == file && o.path.is_some());
        let index = format!("{bare}/index.html");
        let file = [asked, &index].into_iter().find(|file| exists(file) && !moved(file));
        file.map(|file| OutputOutcome::Static(file.to_owned())).or_else(|| self.function_at(bare, &index))
    }

    /// The function at `bare` (a path with no slash at its end), or at `index`, its `index.html`.
    fn function_at(&self, bare: &str, index: &str) -> Option<OutputOutcome> {
        let at = |wanted: &str| self.functions.iter().find(|(at, _)| at.as_str() == wanted);
        at(bare).or_else(|| at(index)).map(|(_, name)| OutputOutcome::Function(name.clone()))
    }

    /// The content type an override gives `file` (a path under `static/`).
    pub fn content_type(&self, file: &str) -> Option<&str> {
        let file = CanonicalPath::of(file);
        self.overrides.iter().find(|o| o.file == file).and_then(|o| o.content_type.as_deref())
    }
}

/// `path` without the slash at its end: nothing, for the root.
fn bare(path: &str) -> &str {
    path.strip_suffix('/').unwrap_or(path)
}

#[cfg(test)]
#[path = "build_output_found_tests.rs"]
mod tests;
