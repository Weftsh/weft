//! The token `weft login` keeps, per control plane, in `credentials.json` in the user's config directory
//! (`WEFT_CONFIG_DIR`, else `$XDG_CONFIG_HOME/weft`, else `~/.config/weft`), readable by them alone.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Serialize, Deserialize)]
struct Credentials {
    /// The control plane's URL to the token for it.
    tokens: BTreeMap<String, String>,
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

fn read(env: &impl Fn(&str) -> Option<String>) -> Credentials {
    file(env)
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn write(env: &impl Fn(&str) -> Option<String>, credentials: &Credentials) -> std::io::Result<PathBuf> {
    let path =
        file(env).ok_or_else(|| std::io::Error::other("no config directory: set WEFT_CONFIG_DIR or HOME"))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temp = path.with_extension("json.tmp");
    let json = serde_json::to_vec_pretty(credentials).map_err(std::io::Error::other)?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    std::io::Write::write_all(&mut options.open(&temp)?, &json)?;
    std::fs::rename(&temp, &path)?;
    Ok(path)
}

pub(crate) fn token(env: &impl Fn(&str) -> Option<String>, api: &str) -> Option<String> {
    read(env).tokens.remove(api.trim_end_matches('/'))
}

pub(crate) fn save(
    env: &impl Fn(&str) -> Option<String>,
    api: &str,
    token: &str,
) -> std::io::Result<PathBuf> {
    let mut credentials = read(env);
    credentials.tokens.insert(api.trim_end_matches('/').to_owned(), token.to_owned());
    write(env, &credentials)
}

/// Forgets the token for `api`; says whether there was one.
pub(crate) fn forget(env: &impl Fn(&str) -> Option<String>, api: &str) -> std::io::Result<bool> {
    let mut credentials = read(env);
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
        assert_eq!(token(&env, "https://cp.example").as_deref(), Some("wbt_one"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join("credentials.json")).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        assert!(forget(&env, "https://cp.example").unwrap());
        assert_eq!(token(&env, "https://cp.example"), None);
        assert_eq!(token(&env, "http://127.0.0.1:4700").as_deref(), Some("wbt_two"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
