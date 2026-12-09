//! The system a site's build runs on in place of the server's own (decision 0158): Ruby's, for Jekyll and Middleman,
//! as Vercel's build image has Ruby, Bundler and a compiler for the gems that build native code. Its commands find
//! the gems the install put in the project's `vendor` folder, where Vercel's builds put them.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BuildSystem {
    Ruby,
}

impl BuildSystem {
    /// As a person reads it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Ruby => "Ruby",
        }
    }

    /// The image the system comes from unless the server names another: Ruby's official image, at the Ruby line
    /// Vercel's build image has, on Debian with its compiler, pinned by its digest (an index of each processor's).
    pub const fn image(self) -> &'static str {
        match self {
            Self::Ruby => {
                "docker.io/library/ruby:3.3.14-bookworm@sha256:\
                 ee10e54a2f6f8c726fc9bcccd1a1fc130117533a9442618c9ac7c2b753d58a9a"
            }
        }
    }

    /// The folder of gems a build's own `gem` installs into, which Bundler installs into too: Ruby 3.3's.
    const GEMS: &'static str = "vendor/bundle/ruby/3.3.0";

    /// The variables every command of a build in `dir` (the project's folder) has on it: Bundler's settings as
    /// Vercel's install gives them (`@vercel/static-build`), which the build's own commands keep, so that `bundle exec`
    /// and the programs in `vendor/bin` find what the install put in `vendor/bundle`; `GEM_HOME` in that folder, as
    /// Vercel's build sets it, which is where a newer Bundler a lockfile asks for goes; and Bundler's own settings read
    /// from the project's `.bundle`, its default, which an image may have moved (Ruby's official image does).
    pub fn variables(self, dir: &Path) -> Vec<(String, String)> {
        match self {
            Self::Ruby => {
                let settings = [
                    ("BUNDLE_BIN", "vendor/bin"),
                    ("BUNDLE_CACHE_PATH", "vendor/cache"),
                    ("BUNDLE_PATH", "vendor/bundle"),
                    ("BUNDLE_RETRY", "5"),
                    ("BUNDLE_SILENCE_ROOT_WARNING", "1"),
                    ("BUNDLE_DISABLE_SHARED_GEMS", "1"),
                    ("BUNDLE_DISABLE_VERSION_CHECK", "1"),
                ];
                let gems = ("GEM_HOME".to_owned(), dir.join(Self::GEMS).display().to_string());
                let own = ("BUNDLE_APP_CONFIG".to_owned(), dir.join(".bundle").display().to_string());
                settings
                    .map(|(name, value)| (name.to_owned(), value.to_owned()))
                    .into_iter()
                    .chain([gems, own])
                    .collect()
            }
        }
    }

    /// The folders in `dir` whose programs a build's commands after the install find first, as Vercel's put them on
    /// `PATH`: the gems' programs Bundler wrote (`vendor/bin`), then those in `GEM_HOME`.
    pub fn programs(self, dir: &Path) -> Vec<PathBuf> {
        match self {
            Self::Ruby => vec![dir.join("vendor/bin"), dir.join(Self::GEMS).join("bin")],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gives_bundler_vercels_settings_and_gems_a_home_in_the_project() {
        let dir = Path::new("/weft/build/site");
        let variables = BuildSystem::Ruby.variables(dir);
        let get = |name: &str| variables.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str());
        assert_eq!(get("BUNDLE_PATH"), Some("vendor/bundle"));
        assert_eq!(get("BUNDLE_BIN"), Some("vendor/bin"));
        assert_eq!(get("BUNDLE_CACHE_PATH"), Some("vendor/cache"));
        assert_eq!(get("BUNDLE_DISABLE_SHARED_GEMS"), Some("1"));
        assert_eq!(get("GEM_HOME"), Some("/weft/build/site/vendor/bundle/ruby/3.3.0"));
        assert_eq!(get("BUNDLE_APP_CONFIG"), Some("/weft/build/site/.bundle"));
        let programs = BuildSystem::Ruby.programs(dir);
        assert_eq!(programs[0], Path::new("/weft/build/site/vendor/bin"));
        assert_eq!(programs[1], Path::new("/weft/build/site/vendor/bundle/ruby/3.3.0/bin"));
    }

    #[test]
    fn names_rubys_image_by_its_digest() {
        let image = BuildSystem::Ruby.image();
        assert!(image.starts_with("docker.io/library/ruby:3.3."));
        let digest = image.split_once("@sha256:").map(|(_, digest)| digest).unwrap();
        assert_eq!(digest.len(), 64);
        assert!(digest.chars().all(|c| c.is_ascii_hexdigit()));
        // Its Ruby keeps its gems where `GEM_HOME` says: the folder is Ruby 3.3's.
        assert!(BuildSystem::GEMS.ends_with("3.3.0"));
    }

    #[test]
    fn is_kept_by_its_name() {
        assert_eq!(serde_json::to_string(&BuildSystem::Ruby).unwrap(), "\"ruby\"");
        assert_eq!(BuildSystem::Ruby.name(), "Ruby");
    }
}
