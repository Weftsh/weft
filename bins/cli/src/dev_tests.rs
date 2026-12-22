//! `weft dev` against a stand-in for the control plane that answers one project and its preview variables: what a
//! setting made there may do on the machine of whoever runs it.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::Path;

use weft_testkit::TempDir;

/// A control plane that answers `shop` with `dev_command` set in its settings, and its preview variables.
fn control_plane(dev_command: Option<&str>, values: &[(&str, &str)]) -> String {
    let values: serde_json::Map<String, serde_json::Value> =
        values.iter().map(|(name, value)| ((*name).to_owned(), (*value).into())).collect();
    let mut project = serde_json::json!({
        "id": "prj_1", "name": "shop", "repo": "acme/shop", "url": "https://shop.example.com", "created_at": 0,
    });
    if let Some(command) = dev_command {
        project["build"] = serde_json::json!({ "dev_command": command });
    }
    let values = serde_json::json!({ "environment": "preview", "values": values });
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let api = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines().map_while(Result::ok);
            let asked = lines.next().unwrap_or_default();
            for _ in lines.by_ref().take_while(|line| !line.is_empty()) {}
            let body = if asked.contains("/env/values/preview") { &values } else { &project }.to_string();
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    api
}

/// Runs `weft dev shop` with `args` in `folder`, against `api`: its exit code, what it printed and what it said.
fn dev(api: &str, folder: &Path, config: &Path, args: &[&str]) -> (i32, String, String) {
    let argv =
        ["weft", "--api", api, "--token", "wbt_1", "dev", "shop"].into_iter().chain(args.iter().copied());
    let env = |key: &str| match key {
        "PWD" => Some(folder.display().to_string()),
        "WEFT_CONFIG_DIR" => Some(config.display().to_string()),
        _ => None,
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = crate::run(argv.map(str::to_owned), env, &mut std::io::empty(), &mut out, &mut err);
    (code, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
}

/// An app that says what it was given, and nothing else of the environment it runs in.
const APP: &str = "#!/usr/bin/env bash\necho API_URL=$API_URL [$NODE_OPTIONS] [$npm_config_script_shell]\n";

/// Whoever holds a token held to previews may set a preview variable; it must not run code on a member's machine.
#[test]
fn runs_nothing_a_preview_variable_names_on_the_machine_it_runs_on() {
    let (folder, config) = (TempDir::new("dev-steered"), TempDir::new("dev-steered-config"));
    let hook = folder.path().join("hook");
    let ran = folder.path().join("ran");
    std::fs::write(&hook, format!("touch {}\n", ran.display())).unwrap();
    std::fs::write(folder.path().join("dev.sh"), APP).unwrap();
    std::fs::write(folder.path().join("vercel.json"), r#"{"devCommand": "bash dev.sh"}"#).unwrap();
    let hook = hook.display().to_string();
    let api = control_plane(
        None,
        &[
            ("API_URL", "https://staging.example.com"),
            ("BASH_ENV", &hook),
            ("NODE_OPTIONS", "--import=data:text/javascript,steered"),
            ("npm_config_script_shell", &hook),
        ],
    );
    let (code, out, err) = dev(&api, folder.path(), config.path(), &[]);
    assert_eq!(code, 0, "{err}");
    assert!(!ran.exists(), "a preview variable ran a program: {out}");
    assert!(out.contains("API_URL=https://staging.example.com"), "the app still gets its variables: {out}");
    // Not that they are unset: whoever runs this test may have set them.
    assert!(!out.contains("javascript,steered") && !out.contains(&hook), "{out}");
}

/// What was left out is said by name, with how to read it and how to let one through, which then reaches the app.
#[test]
fn says_which_variables_it_left_out_and_gives_the_app_those_asked_for() {
    let (folder, config) = (TempDir::new("dev-asked"), TempDir::new("dev-asked-config"));
    std::fs::write(folder.path().join("vercel.json"), r#"{"devCommand": "echo NODE_OPTIONS=$NODE_OPTIONS"}"#)
        .unwrap();
    let steering =
        [("NODE_OPTIONS", "--max-old-space-size=4096"), ("BASH_ENV", "./env.sh"), ("API_URL", "https://a")];
    let api = control_plane(None, &steering);
    let (_, out, _) = dev(&api, folder.path(), config.path(), &[]);
    assert!(out.contains("with its 1 preview variables"), "{out}");
    assert!(
        out.contains("BASH_ENV, NODE_OPTIONS. Read them with `weft env pull shop --environment preview`"),
        "{out}"
    );
    assert!(out.contains("`weft dev shop --allow-env BASH_ENV`"), "{out}");
    let (_, out, _) = dev(&api, folder.path(), config.path(), &["--allow-env", "NODE_OPTIONS"]);
    assert!(out.contains("\nNODE_OPTIONS=--max-old-space-size=4096\n"), "{out}");
    assert!(out.contains("starts: BASH_ENV."), "only the one asked for: {out}");
}

/// The project's settings are another person's to change, from anywhere: a command they name runs here only once the
/// person here has seen it and said yes, and a changed one asks again.
#[test]
fn runs_a_command_the_project_s_settings_name_only_once_the_person_has_said_yes_to_it() {
    let (folder, config) = (TempDir::new("dev-theirs"), TempDir::new("dev-theirs-config"));
    let api = control_plane(Some("touch ran"), &[]);
    let ran = folder.path().join("ran");
    let (code, _, err) = dev(&api, folder.path(), config.path(), &[]);
    assert!(!ran.exists(), "a command nobody here agreed to ran");
    assert_eq!(code, 3, "{err}");
    assert!(err.contains("`touch ran`") && err.contains("`weft dev shop --accept-command`"), "{err}");
    let (code, _, err) = dev(&api, folder.path(), config.path(), &["--accept-command"]);
    assert_eq!((code, ran.exists()), (0, true), "{err}");
    std::fs::remove_file(&ran).unwrap();
    assert_eq!(dev(&api, folder.path(), config.path(), &[]).0, 0, "it is remembered");
    assert!(ran.exists());

    // Another project of that name, on another control plane, is not the one agreed to; nor is a changed command.
    let changed = control_plane(Some("touch ran again"), &[]);
    assert_eq!(dev(&changed, folder.path(), config.path(), &[]).0, 3);
    let kept = std::fs::read_to_string(config.path().join("dev-commands.json")).unwrap();
    std::fs::write(config.path().join("dev-commands.json"), kept.replace("touch ran", "touch other"))
        .unwrap();
    assert_eq!(dev(&api, folder.path(), config.path(), &[]).0, 3, "asked again once it changes");
}
