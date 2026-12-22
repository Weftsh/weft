//! A server as Weft's install leaves it: the home of the agent's user is its data folder (`install.rs`), which the wall
//! hides from what it runs.

use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use weft_ports::ImageBuilder;
use weft_testkit::TempDir;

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
    let own = Own::new("installed").over(home.clone()).with_base();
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
    own.buildah.pull(&own.store(SHOP), "weft-own:1", Duration::from_secs(60), &log).unwrap();
    let said = std::fs::read_to_string(&log).unwrap();
    assert!(said.contains("registry own.example is blocked"), "read of its user's settings: {said}");
    own.buildah.prune_unused();
    assert!(!shared.exists(), "no build reads it any more");
    assert!(own.build(&checkout).log.contains("Using cache"), "the project's own stays");
}
