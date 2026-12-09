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
