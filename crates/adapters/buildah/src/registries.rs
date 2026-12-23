//! Ensures buildah resolves unqualified Docker Hub image names (such as `FROM node:22-alpine` or
//! `COPY --from=user/repo:tag`) without prompting for a registry on a TTY.
//!
//! New servers get `/etc/containers/registries.conf.d/99-weft-dockerhub.conf` from Weft's installer; calling
//! `ensure_dockerhub_search` before each build also fixes existing servers on upgrade, falling back to the agent
//! user's own containers config directory when `/etc/containers/registries.conf.d` is owned by root.

use std::path::{Path, PathBuf};

const SYSTEM_DROPIN_DIR: &str = "/etc/containers/registries.conf.d";
const DROPIN_NAME: &str = "99-weft-dockerhub.conf";
const DOCKERHUB_CONF: &str = "unqualified-search-registries = [\"docker.io\"]\n";

/// Idempotently ensures buildah has `unqualified-search-registries = ["docker.io"]` configured, either in
/// `/etc/containers/registries.conf.d/99-weft-dockerhub.conf` or (when running non-root) under the user's
/// containers config directory.
pub(crate) fn ensure_dockerhub_search() {
    let user_config = user_config_dir();
    let _ = ensure_dockerhub_search_in(Path::new(SYSTEM_DROPIN_DIR), user_config.as_deref());
}

fn user_config_dir() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(xdg));
    }
    std::env::var_os("HOME").filter(|v| !v.is_empty()).map(|home| PathBuf::from(home).join(".config"))
}

/// Where every user's buildah reads the certificates of registries, with the key some take a sign-in from.
const CERTIFICATES: [&str; 2] = ["/etc/containers/certs.d", "/etc/docker/certs.d"];

/// The folders of the agent user's own buildah reads. All of them say how each registry is reached; `signing_in`, also
/// who signs in to it as whom (containers-auth.json(5)).
pub(crate) fn settings(signing_in: bool) -> Vec<PathBuf> {
    let set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    let mut folders = vec![user_config_dir().map(|dir| dir.join("containers"))];
    if signing_in {
        folders.push(set("HOME").map(|home| home.join(".docker")));
        folders.push(set("XDG_RUNTIME_DIR").map(|dir| dir.join("containers")));
        folders.push(Some(PathBuf::from(format!("/run/containers/{}", rustix::process::geteuid().as_raw()))));
    }
    folders.into_iter().flatten().filter(|dir| dir.is_dir()).collect()
}

/// The files that hold a sign-in where buildah finds how a registry is reached.
pub(crate) fn sign_ins() -> Vec<PathBuf> {
    let user = user_config_dir().map(|dir| dir.join("containers"));
    let mut files: Vec<PathBuf> = user.iter().map(|dir| dir.join("auth.json")).collect();
    let certificates = user.map(|dir| dir.join("certs.d")).into_iter().chain(CERTIFICATES.map(PathBuf::from));
    for registry in certificates.flat_map(|dir| within(&dir)) {
        files.extend(within(&registry).into_iter().filter(|file| file.extension() == Some("key".as_ref())));
    }
    files.retain(|file| file.is_file());
    files
}

fn within(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().map(|entry| entry.path()).collect()
}

fn has_unqualified_search(path: &Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|content| content.contains("unqualified-search-registries"))
}

fn write_dropin(dir: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(DROPIN_NAME);
    if !has_unqualified_search(&path) {
        std::fs::write(&path, DOCKERHUB_CONF)?;
    }
    Ok(path)
}

fn ensure_dockerhub_search_in(system_dir: &Path, user_config_dir: Option<&Path>) -> Option<PathBuf> {
    let system_dropin = system_dir.join(DROPIN_NAME);
    if has_unqualified_search(&system_dropin) {
        return Some(system_dropin);
    }
    if let Ok(path) = write_dropin(system_dir) {
        return Some(path);
    }
    let containers_dir = user_config_dir?.join("containers");
    let dropin = write_dropin(&containers_dir.join("registries.conf.d")).ok();
    let user_conf = containers_dir.join("registries.conf");
    if !user_conf.exists() {
        let _ = std::fs::create_dir_all(&containers_dir);
        let _ = std::fs::write(&user_conf, DOCKERHUB_CONF);
    }
    dropin.or_else(|| user_conf.exists().then_some(user_conf))
}

#[cfg(test)]
mod tests {
    use super::*;
    use weft_testkit::TempDir;

    #[test]
    fn writes_system_dropin_when_writable_and_stays_idempotent() {
        let dir = TempDir::new("weft-reg-sys");
        let system = dir.path().join("etc-registries.conf.d");
        let user = dir.path().join("user-config");

        let written = ensure_dockerhub_search_in(&system, Some(&user)).expect("system dropin written");
        assert_eq!(written, system.join(DROPIN_NAME));
        assert_eq!(std::fs::read_to_string(&written).unwrap(), DOCKERHUB_CONF);
        assert!(!user.exists(), "user fallback is not touched when system dropin succeeds");

        // Second call is a no-op and keeps the file intact.
        let again = ensure_dockerhub_search_in(&system, Some(&user)).expect("idempotent");
        assert_eq!(again, written);
        assert_eq!(std::fs::read_to_string(&written).unwrap(), DOCKERHUB_CONF);
    }

    #[test]
    fn falls_back_to_user_config_when_system_dir_is_not_writable() {
        let dir = TempDir::new("weft-reg-user");
        // A regular file where a directory is expected makes create_dir_all fail, as EACCES does for non-root.
        let blocked_system = dir.path().join("blocked");
        std::fs::write(&blocked_system, "not a dir").unwrap();
        let user = dir.path().join("user-config");

        let written = ensure_dockerhub_search_in(&blocked_system, Some(&user)).expect("user fallback");
        let expected_dropin = user.join("containers/registries.conf.d").join(DROPIN_NAME);
        let expected_conf = user.join("containers/registries.conf");
        assert_eq!(written, expected_dropin);
        assert_eq!(std::fs::read_to_string(&expected_dropin).unwrap(), DOCKERHUB_CONF);
        assert_eq!(std::fs::read_to_string(&expected_conf).unwrap(), DOCKERHUB_CONF);
    }

    #[test]
    fn does_not_overwrite_existing_user_registries_conf() {
        let dir = TempDir::new("weft-reg-keep");
        let blocked_system = dir.path().join("blocked");
        std::fs::write(&blocked_system, "not a dir").unwrap();
        let user = dir.path().join("user-config");
        let user_conf = user.join("containers/registries.conf");
        std::fs::create_dir_all(user_conf.parent().unwrap()).unwrap();
        std::fs::write(&user_conf, "# custom user config\n").unwrap();

        ensure_dockerhub_search_in(&blocked_system, Some(&user)).expect("user dropin");
        assert_eq!(std::fs::read_to_string(&user_conf).unwrap(), "# custom user config\n");
        assert_eq!(
            std::fs::read_to_string(user.join("containers/registries.conf.d").join(DROPIN_NAME)).unwrap(),
            DOCKERHUB_CONF
        );
    }
}
