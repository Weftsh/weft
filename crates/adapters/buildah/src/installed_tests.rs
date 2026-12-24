//! A server as Weft's install leaves it: the home of the agent's user is its data folder (`install.rs`), which the wall
//! hides from what it runs.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use weft_ports::ImageBuilder;
use weft_testkit::TempDir;

use super::run::Limit;
use super::testing::{Own, SHOP};

/// Set where the test runs itself again, as its home can be told no other way.
const AT_HOME: &str = "WEFT_TEST_AT_HOME";

/// What a user may say of registries in a home: here, of one that nothing may be pulled from.
const SETTINGS: &str = r#"[aliases]
"weft-own" = "own.example/ours"
[[registry]]
location = "own.example"
blocked = true
"#;

/// Prints what buildah finds of the user's sign-ins as it pulls an image that takes one.
const SIGNS_IN: &str = r#"case "$*" in --root*' pull '*'/private:1')
  cat "$HOME/.docker/config.json" "$HOME/.config/containers/auth.json"; exit 1;;
esac"#;

#[test]
fn builds_where_the_home_of_the_agents_user_is_the_data_folder() {
    if std::env::var_os(AT_HOME).is_none() {
        let home = TempDir::new("buildah-home");
        let name = "installed_tests::builds_where_the_home_of_the_agents_user_is_the_data_folder";
        let mut again = Command::new(std::env::current_exe().unwrap());
        for name in ["XDG_CONFIG_HOME", "XDG_DATA_HOME"] {
            again.env_remove(name);
        }
        let ran = again
            .args([name, "--exact", "--nocapture"])
            .envs([("HOME", home.path().as_os_str()), (AT_HOME, "1".as_ref())])
            .output()
            .unwrap();
        let said =
            format!("{}{}", String::from_utf8_lossy(&ran.stdout), String::from_utf8_lossy(&ran.stderr));
        assert!(ran.status.success() && said.contains(" 1 passed"), "{said}");
        return;
    }
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let own = Own::wrapped("installed", SIGNS_IN).over(home.clone()).with_base();
    // Where the agent before this version kept every project's images, and what the user's settings say of registries.
    let (shared, settings) =
        (home.join(".local/share/containers/storage"), home.join(".config/containers/registries.conf.d"));
    std::fs::create_dir_all(shared.join("overlay")).unwrap();
    std::fs::create_dir_all(&settings).unwrap();
    std::fs::write(settings.join("own.conf"), SETTINGS).unwrap();
    let dockerfile = "FROM localhost/base\nRUN echo hello >/hello\n";
    let checkout = own.checkout("shop", &[("Dockerfile", dockerfile)]);
    assert_eq!(own.build(&checkout).file("hello"), "hello\n");
    let log = home.join("log");
    own.buildah
        .pull(&own.store(SHOP), "weft-own:1", &Limit::from_now(Duration::from_secs(60)), &log)
        .unwrap();
    let said = std::fs::read_to_string(&log).unwrap();
    assert!(said.contains("registry own.example is blocked"), "read of its user's settings: {said}");
    own.buildah.prune_unused();
    assert!(!shared.exists(), "no build reads it any more");
    assert!(own.build(&checkout).log.contains("Using cache"), "the project's own stays");
    only_a_pull_finds_a_sign_in(&own, &home);
}

/// Whoever may push a branch could else sign in to the registry as the one who runs the server.
fn only_a_pull_finds_a_sign_in(own: &Own, home: &Path) {
    let files = [
        (".docker/config.json", "docker-s3cr3t"),
        (".config/containers/auth.json", "auth-s3cr3t"),
        (".config/containers/certs.d/own.example/client.key", "key-s3cr3t"),
        (".config/containers/registries.conf.d/plain", "plain"),
    ];
    let look = files.map(|(name, text)| {
        let path = home.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, format!("{text}\n")).unwrap();
        format!("read -r l </s{} && echo $l >>/found", path.display())
    });
    let step = format!(
        "RUN --mount=type=cache,id=../../../../../../../../../../../..,target=/s {}; echo >>/found",
        look.join("; ")
    );
    let dockerfile = format!("FROM localhost/base\n{step}\n");
    let built = own.build(&own.checkout("signs-in", &[("Dockerfile", &dockerfile)]));
    // Ubuntu 26.04's buildah keeps that mount to a folder of its own, where there is nothing to find.
    let found = built.file("found");
    assert!(["", "{}\n{}\nplain"].contains(&found.trim()), "{found}\n{}", built.log);
    let log = home.join("log");
    own.buildah
        .pull(&own.store(SHOP), "own.example/private:1", &Limit::from_now(Duration::from_secs(60)), &log)
        .unwrap();
    let said = std::fs::read_to_string(&log).unwrap();
    assert!(said.contains("docker-s3cr3t") && said.contains("auth-s3cr3t"), "{said}");
}
