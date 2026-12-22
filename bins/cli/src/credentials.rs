//! The token `weft login` keeps, per control plane, in `credentials.json` in the user's config directory
//! (`WEFT_CONFIG_DIR`, else `$XDG_CONFIG_HOME/weft`, else `~/.config/weft`), readable by them alone. Only a file that
//! is not there holds no token: one that cannot be read or understood is an error that names it, as taking it for an
//! empty one would say a token is forgotten while it is still on disk, or lose every other control plane's.

use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::whole;

#[derive(Default, Serialize, Deserialize)]
struct Credentials {
    /// The control plane's URL to the token for it.
    tokens: BTreeMap<String, String>,
}

/// The control planes it holds a token for, never a token.
impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.tokens.keys()).finish()
    }
}

pub(crate) fn dir(env: &impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    env("WEFT_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| env("XDG_CONFIG_HOME").map(|d| PathBuf::from(d).join("weft")))
        .or_else(|| env("HOME").map(|h| PathBuf::from(h).join(".config").join("weft")))
        .or_else(|| env("APPDATA").map(|d| PathBuf::from(d).join("weft")))
}

fn file(env: &impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    dir(env).map(|d| d.join("credentials.json"))
}

fn read(env: &impl Fn(&str) -> Option<String>) -> io::Result<Credentials> {
    file(env).map_or_else(|| Ok(Credentials::default()), |path| whole::read_json(&path))
}

fn write(env: &impl Fn(&str) -> Option<String>, credentials: &Credentials) -> io::Result<PathBuf> {
    let path =
        file(env).ok_or_else(|| io::Error::other("no config directory: set WEFT_CONFIG_DIR or HOME"))?;
    whole::write_json(&path, credentials)?;
    Ok(path)
}

/// The token for `api`, when it holds one.
pub(crate) fn token(env: &impl Fn(&str) -> Option<String>, api: &str) -> io::Result<Option<String>> {
    Ok(read(env)?.tokens.remove(api.trim_end_matches('/')))
}

pub(crate) fn save(env: &impl Fn(&str) -> Option<String>, api: &str, token: &str) -> io::Result<PathBuf> {
    let mut credentials = read(env)?;
    credentials.tokens.insert(api.trim_end_matches('/').to_owned(), token.to_owned());
    write(env, &credentials)
}

/// Forgets the token for `api`; says whether there was one.
pub(crate) fn forget(env: &impl Fn(&str) -> Option<String>, api: &str) -> io::Result<bool> {
    let mut credentials = read(env)?;
    let had = credentials.tokens.remove(api.trim_end_matches('/')).is_some();
    if had {
        write(env, &credentials)?;
    }
    Ok(had)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_a_token_per_control_plane_and_forgets_one() {
        let dir = std::env::temp_dir().join(format!("weft-cli-credentials-{}", std::process::id()));
        let path = dir.to_string_lossy().into_owned();
        let env = move |key: &str| (key == "WEFT_CONFIG_DIR").then(|| path.clone());
        save(&env, "https://cp.example/", "wbt_one").unwrap();
        save(&env, "http://127.0.0.1:4700", "wbt_two").unwrap();
        assert_eq!(token(&env, "https://cp.example").unwrap().as_deref(), Some("wbt_one"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join("credentials.json")).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        assert!(forget(&env, "https://cp.example").unwrap());
        assert_eq!(token(&env, "https://cp.example").unwrap(), None);
        assert_eq!(token(&env, "http://127.0.0.1:4700").unwrap().as_deref(), Some("wbt_two"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A config folder of its own for one test, holding `credentials.json` as `kept` makes it.
    fn keeping(
        label: &str,
        kept: impl Fn(&std::path::Path),
    ) -> (weft_testkit::TempDir, impl Fn(&str) -> Option<String>) {
        let dir = weft_testkit::TempDir::new(label);
        kept(&dir.path().join("credentials.json"));
        let path = dir.path().to_string_lossy().into_owned();
        (dir, move |key: &str| (key == "WEFT_CONFIG_DIR").then(|| path.clone()))
    }

    #[test]
    fn never_reads_a_file_it_cannot_read_as_one_that_holds_no_token() {
        let api = "https://cp.example";
        // A stray character after a hand edit, and a file that cannot be opened and read (here, a folder).
        let edited = "{\"tokens\": {\"https://cp.example\": \"wbt_kept\"},}";
        let (dir, env) = keeping("credentials-edited", |file| std::fs::write(file, edited).unwrap());
        let (closed, closed_env) = keeping("credentials-closed", |file| std::fs::create_dir(file).unwrap());
        let named = |refused: std::io::Error| {
            let said = refused.to_string();
            assert!(said.contains("credentials.json") && !said.contains("wbt_"), "{said}");
        };
        named(forget(&env, api).expect_err("the token is still there"));
        named(save(&env, api, "wbt_new").expect_err("the others' tokens would be lost"));
        named(token(&env, api).expect_err("not the same as having signed in nowhere"));
        assert_eq!(std::fs::read_to_string(dir.path().join("credentials.json")).unwrap(), edited);
        named(forget(&closed_env, api).expect_err("nothing says it holds no token"));
        assert!(closed.path().join("credentials.json").is_dir());
    }
}
