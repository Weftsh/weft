//! What a project's builds keep for the next one (decision 0079): production's builds and previews' each keep
//! their own, a framework's cache folder is put back before a build, and a project can say to build from nothing.

use std::collections::BTreeMap;

/// The most a project's build cache may hold, as Vercel's, 5 GB on every build machine since it raised it (decision
/// 0155): past it, it is dropped and the next build starts from nothing.
pub const BUILD_CACHE_LIMIT_BYTES: u64 = 5 << 30;

/// The project variable that starts a build from nothing, as on Vercel.
pub const FORCE_NO_BUILD_CACHE: &str = "VERCEL_FORCE_NO_BUILD_CACHE";

/// Whose cache a build starts from and keeps: a preview's build, from any branch, never changes what production's
/// next build starts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheKind {
    Production,
    Previews,
}

impl CacheKind {
    pub const fn of(production: bool) -> Self {
        if production { Self::Production } else { Self::Previews }
    }

    /// Its name in folders and in the bucket (`cache/<project>/<name>.tar.gz`).
    pub const fn name(self) -> &'static str {
        match self {
            Self::Production => "production",
            Self::Previews => "previews",
        }
    }

    /// The build whose cache this is, in a person's words.
    pub const fn last_build(self) -> &'static str {
        match self {
            Self::Production => "production's last build",
            Self::Previews => "the last preview's build",
        }
    }
}

/// Whose builds from a Dockerfile share what the image builder keeps between them: the layers a build starts from, the
/// folders its steps mount as caches, and the images it can name. A build with another reads none of it and changes
/// none of it, so a preview's Dockerfile, from any branch, never leaves anything in production's next image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageCache<'a> {
    /// A project's, by its id: its production's builds, or its previews'.
    Project(&'a str, CacheKind),
    /// The images Weft builds for itself on a server from references it pins (decisions 0084 and 0158).
    Weft,
}

impl ImageCache<'_> {
    /// The name of the folder it is kept in, no two the same; none for an id that is no folder's name.
    pub fn folder(self) -> Option<String> {
        match self {
            Self::Weft => Some("weft".to_owned()),
            Self::Project(id, kind) => {
                let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
                (!id.is_empty() && id.chars().all(plain)).then(|| format!("{id}.{}", kind.name()))
            }
        }
    }
}

/// The folders, inside the project's directory, where a framework caches its work between builds: put back before
/// the commands run and kept again once they succeed. `framework` is the preset's id (`nextjs`). They are those of
/// each preset's `cachePattern` in Vercel's frameworks list (decision 0155), Jekyll's and Middleman's the gems Bundler
/// installed in `vendor` (decision 0158).
pub fn framework_caches(framework: Option<&str>) -> &'static [&'static str] {
    match framework {
        Some("nextjs") => &[".next/cache"],
        // Gatsby builds again only what changed from what both hold: one without the other is no cache.
        Some("gatsby") => &[".cache", "public"],
        Some("eleventy") => &[".cache"],
        Some("nuxtjs") => &[".nuxt"],
        Some("jekyll" | "middleman") => &["vendor/bin", "vendor/cache", "vendor/bundle"],
        _ => &[],
    }
}

/// Whether the project's variables say to start this build from nothing: `VERCEL_FORCE_NO_BUILD_CACHE` set to 1.
pub fn forced_cold(env: &BTreeMap<String, String>) -> bool {
    env.get(FORCE_NO_BUILD_CACHE).is_some_and(|value| matches!(value.trim(), "1" | "true"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_production_and_previews_apart() {
        assert_eq!(CacheKind::of(true).name(), "production");
        assert_eq!(CacheKind::of(false).name(), "previews");
    }

    #[test]
    fn keeps_every_projects_images_and_each_kinds_apart() {
        use CacheKind::{Previews, Production};
        let of = |id, kind| ImageCache::Project(id, kind).folder();
        assert_eq!(of("prj_shop", Production).as_deref(), Some("prj_shop.production"));
        assert_eq!(of("prj_shop", Previews).as_deref(), Some("prj_shop.previews"));
        assert_eq!(ImageCache::Weft.folder().as_deref(), Some("weft"), "no project's: theirs all hold a dot");
        for id in ["", "..", "a/b", "../prj_other", "prj.shop"] {
            assert_eq!(of(id, Production), None, "{id}");
        }
    }

    #[test]
    fn keeps_the_folders_vercel_keeps_for_each_framework_and_nothing_for_others() {
        assert_eq!(framework_caches(Some("nextjs")), [".next/cache"]);
        assert_eq!(framework_caches(Some("gatsby")), [".cache", "public"]);
        assert_eq!(framework_caches(Some("eleventy")), [".cache"]);
        assert_eq!(framework_caches(Some("nuxtjs")), [".nuxt"]);
        assert_eq!(framework_caches(Some("jekyll")), ["vendor/bin", "vendor/cache", "vendor/bundle"]);
        assert_eq!(framework_caches(Some("middleman")), ["vendor/bin", "vendor/cache", "vendor/bundle"]);
        assert!(framework_caches(Some("astro")).is_empty());
        assert!(framework_caches(None).is_empty());
    }

    #[test]
    fn builds_from_nothing_only_when_the_variable_says_one() {
        let with = |value: &str| BTreeMap::from([(FORCE_NO_BUILD_CACHE.to_owned(), value.to_owned())]);
        assert!(forced_cold(&with("1")));
        assert!(forced_cold(&with("true")));
        assert!(!forced_cold(&with("0")));
        assert!(!forced_cold(&BTreeMap::new()));
    }
}
