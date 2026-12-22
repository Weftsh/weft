//! `typed.rs`'s tests: a value is taken whatever it starts with, and none is ever said back.

use super::*;

/// A command line as a shell hands it over.
fn line(words: &[&str]) -> Vec<String> {
    std::iter::once("weft").chain(words.iter().copied()).map(str::to_owned).collect()
}

fn value(words: &[&str]) -> Option<String> {
    match command_line(&line(words)).unwrap().command {
        Command::Env(EnvCommand::Set { value, .. }) => value.map(|value| value.0),
        other => panic!("{other:?}"),
    }
}

/// Shaped as a private key, and none: in two pieces, for the secret scan.
const KEY: &str = concat!("-----BEGIN PRIVATE", " KEY-----\nTUlJc2VjcmV0=\n-----END PRIVATE", " KEY-----");

#[test]
fn takes_a_value_that_starts_with_a_dash() {
    for typed in [KEY, "-s3cret", "-h4rd", "-5", "-", "--max-old-space-size=4096", "--no-deprecation", "---"]
    {
        assert_eq!(value(&["env", "set", "shop", "A_KEY", typed]).as_deref(), Some(typed));
        let flags = ["env", "set", "shop", "A_KEY", "--environment", "production", typed, "--dry-run"];
        assert_eq!(value(&flags).as_deref(), Some(typed), "between its flags");
        assert_eq!(value(&["env", "set", "shop", "A_KEY", "--", typed]).as_deref(), Some(typed));
    }
}

#[test]
fn reads_its_own_flags_where_the_value_is_left_out() {
    let cli = command_line(&line(&["env", "set", "shop", "A_KEY", "--dry-run", "--environment=preview"]));
    let Command::Env(EnvCommand::Set { value, environment, dry_run, .. }) = cli.unwrap().command else {
        panic!("not `env set`")
    };
    assert_eq!((value, environment.as_deref(), dry_run), (None, Some("preview"), true));
}

/// A misspelt flag is not set as the value, and `--` says that it is one.
#[test]
fn takes_no_misspelt_flag_for_the_value() {
    for (typed, meant) in [
        ("--dry-rn", "--dry-run"),
        ("--dryrun", "--dry-run"),
        ("--dry", "--dry-run"),
        ("--enviroment=production", "--environment"),
        ("--env=production", "--environment"),
        ("--no-deploy", "--no-redeploy"),
        ("--jsn", "--json"),
    ] {
        let error = command_line(&line(&["env", "set", "shop", "A_KEY", typed])).unwrap_err();
        let said = error.render().to_string();
        assert_eq!(error.exit_code(), 2);
        assert!(said.contains(&format!("did you mean `{meant}`?")), "{typed}: {said}");
        assert_eq!(value(&["env", "set", "shop", "A_KEY", "--", typed]).as_deref(), Some(typed));
    }
}

/// Every way to write the command wrong, with every shape of value: what is printed holds none of it.
#[test]
fn never_says_a_value_back() {
    for secret in [KEY, "-s3cret", "--s3cret=more", "postgres://a:s3cret@db/shop", "two s3cret words"] {
        let glued = format!("DATABASE_URL={secret}");
        let on_a_switch = format!("--dry-run={secret}");
        let lines: [&[&str]; 12] = [
            &["env", "set", "shop", "A_KEY", "a", secret],
            &["env", "set", "shop", "A_KEY", secret, secret],
            &["env", "set", "shop", "A_KEY", secret, "--enviroment", "production"],
            &["env", "set", "shop", "A_KEY", "--dry-run", "a", "--", secret],
            &["env", "set", "shop", "A_KEY", &on_a_switch],
            &["env", "set", "shop", secret],
            &["env", "set", "shop", &glued],
            &["env", "set", secret],
            &["--json", "env", "--", secret],
            &["env", &glued],
            &["env", secret],
            &["env", "unset", "shop", "A_KEY", secret],
        ];
        for words in lines {
            let (mut out, mut err) = (Vec::new(), Vec::new());
            // A closed port: what gets past the parser fails there, and says why.
            let env = |key: &str| (key == "WEFT_API_URL").then(|| "http://127.0.0.1:9".to_owned());
            let code = crate::run(line(words), env, &mut &b"piped"[..], &mut out, &mut err);
            let said = String::from_utf8([out, err].concat()).unwrap();
            assert!(code != 0 && !said.is_empty(), "{words:?}: {code} {said}");
            assert!(!said.contains("s3cret") && !said.contains("BEGIN"), "{words:?}: {said}");
            assert!(!said.contains("TUlJc2VjcmV0"), "{words:?}: {said}");
        }
    }
}

#[test]
fn still_names_what_it_could_not_read_elsewhere() {
    let error = command_line(&line(&["deploys", "list"])).unwrap_err().render().to_string();
    assert!(error.contains("'deploys'"), "{error}");
    let error = command_line(&line(&["env", "set", "shop"])).unwrap_err().render().to_string();
    assert!(error.contains("<KEY>"), "{error}");
}
