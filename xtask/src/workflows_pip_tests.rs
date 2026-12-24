use super::{found_in, installs_into_the_system};

fn refused(line: &str) -> bool {
    !found_in("tools/a.sh", line).is_empty()
}

/// `tools/e2e/route53.sh`, lines 2 and 19, and `tools/chaos-test.sh`, lines 21 and 29, at 42c1c0bf.
const TOLD_TO_INSTALL: [&str; 4] = [
    "# Route 53 for the flows in docs/e2e.md: moto's (pip install 'moto[server]', which brings boto3), on :4705, with a",
    r#"    command -v moto_server >/dev/null || { echo "moto_server is not installed: pip install 'moto[server]'" >&2; exit 1; }"#,
    "# (initdb, pg_ctl), git, python3, openssl, curl, ss and moto's server (`pip install 'moto[server]'`, or MOTO_SERVER",
    r#"[ -x "$MOTO" ] || { echo "needs moto's server: pip install 'moto[server]', or MOTO_SERVER naming it" >&2; exit 2; }"#,
];

#[test]
fn refuses_what_told_people_to_install_moto_into_the_systems_python() {
    for line in TOLD_TO_INSTALL {
        let found = found_in("tools/e2e/route53.sh", &format!("#!/bin/bash\n{line}\n"));
        assert_eq!(found.len(), 1, "{line}: {found:?}");
        for said in [
            "tools/e2e/route53.sh:2: `pip install` ",
            "`python3 -m venv ~/.cache/weft-<tool>`",
            "`~/.cache/weft-<tool>/bin/pip install <package>`",
        ] {
            assert!(found[0].contains(said), "{said}: {found:?}");
        }
    }
}

#[test]
fn refuses_every_way_to_call_the_systems_pip() {
    for line in [
        "pip install moto",
        "pip3 install moto",
        "pip3.12 install moto",
        "sudo pip install moto",
        "python3 -m pip install moto",
        "pip --quiet install moto",
        "x=$(pip install moto)",
        "cd a &&pip install moto",
        "/usr/bin/pip install moto",
        "x=$(/usr/bin/pip install moto)",
        "/usr/local/bin/pip3 install moto",
        "~/.cache/a/bin/pip install moto; pip install boto3",
        "python3 -mpip install moto",
        r#""${PIP:-pip3}" install moto"#,
        r#"subprocess.run(["pip", "install", "moto"])"#,
        "pip install${QUIET:+ --quiet} moto",
    ] {
        assert!(refused(line), "{line}");
    }
}

/// QA's and the reviewer's lines on #782, which passed: a message held in a variable or after a written line break.
#[test]
fn refuses_a_message_that_tells_people_to_install_wherever_it_is_held() {
    for line in [
        r#"msg="pip install 'moto[server]'""#,
        r#"HINT="pip3 install boto3""#,
        r#"echo -e "needs moto:\npip install moto""#,
        r#"printf 'needs moto:\n\tpip install moto\n'"#,
        r#"msg="/usr/bin/pip install moto""#,
        r#"echo "run \"pip install moto\"""#,
        r#"echo "needs moto:pip install moto""#,
    ] {
        assert!(refused(line), "{line}");
    }
}

/// The first is QA's on #782: the option's value was taken for pip's command.
#[test]
fn refuses_an_install_after_options_with_values() {
    for line in [
        "pip --cache-dir /tmp/c install x",
        r#"pip3 -q --cache-dir "/tmp/my cache" --proxy "$P" install x"#,
        r#"pip --cache-dir "$(mktemp -d)" install x"#,
    ] {
        assert!(refused(line), "{line}");
    }
}

#[test]
fn reads_a_command_over_several_lines_and_names_its_first() {
    let found = found_in(
        "tools/a.sh",
        "#!/bin/bash\npip --cache-dir /tmp/c \\\n  install \\\n  moto\npip3 install x\n",
    );
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].starts_with("tools/a.sh:2: `pip install` "), "{found:?}");
    assert!(found[1].starts_with("tools/a.sh:5: `pip3 install` "), "{found:?}");
}

#[test]
fn passes_a_virtualenvs_pip_and_what_installs_nothing() {
    for line in [
        // heavy.yml, .github/actions/walk/action.yml, xtask/src/semgrep.rs and tools/walk/run.sh.
        r#"python3 -m venv "$HOME/moto" && "$HOME/moto/bin/pip" install --quiet 'moto[server]==5.2.6'"#,
        r#"python3 -m venv "$WALK_MOTO" && "$WALK_MOTO/bin/pip" install --quiet 'moto[server]==5.2.6'"#,
        r#"{ python3 -m venv "$venv" && "$venv/bin/pip" install -q --disable-pip-version-check -r .semgrep/requirements.txt; }"#,
        r#"python3 -m venv "$MOTO" && "$MOTO/bin/pip" install -q 'moto[server]' || exit 2; }"#,
        "~/.cache/weft-moto/bin/pip install 'moto[server]==5.2.6'",
        "\"$venv\"/bin/pip3 install moto",
        "${venv}/bin/pip install moto",
        "pip --version",
        "npm install pip",
        "pipx install moto",
        "tools/pip.sh install",
        r#"msg="python3 -m venv ~/.cache/a && ~/.cache/a/bin/pip install moto""#,
        r#"echo -e "needs moto:\n~/.cache/a/bin/pip install moto""#,
        r#"pip="$venv/bin/pip"; "$pip" install moto; "${pip}" install boto3"#,
        r#""${PIP:-$venv/bin/pip}" install moto"#,
        "\"$venv/bin/pip\" --cache-dir /tmp/c install moto",
        "pip --version && apt-get install -y jq",
        "pip --version; npm install jq",
        "pip --version | install -m 644 /dev/stdin version",
        "pip list # install nothing",
    ] {
        assert!(!refused(line), "{line}");
    }
}

const WORKFLOW: &str = "\
on: push
jobs:
  a:
    steps:
      # pip install in a comment on the workflow
      - name: pip install, as a name
        run: |
          echo one

          pip install moto
      - run: pip3 install boto3
      - run: python3 -m venv v && v/bin/pip install boto3
";

#[test]
fn reads_what_a_workflow_or_an_action_runs_and_names_its_line() {
    for file in [".github/workflows/a.yml", ".github/actions/a/action.yml"] {
        let found = found_in(file, WORKFLOW);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found[0].starts_with(&format!("{file}:10: `pip install` ")), "{found:?}");
        assert!(found[1].starts_with(&format!("{file}:11: `pip3 install` ")), "{found:?}");
    }
}

/// The files of this repository: heavy.yml's own line, as it is, among them.
#[test]
fn passes_every_script_and_workflow_there_is() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let heavy = ".github/workflows/heavy.yml".to_owned();
    let text = std::fs::read_to_string(root.join(&heavy)).unwrap();
    assert!(super::run_lines(&text).iter().any(|(_, line)| line.contains("/bin/pip\" install")), "{heavy}");
    let files = crate::scan::repo_files(&root).unwrap();
    assert!(files.contains(&heavy));
    assert_eq!(installs_into_the_system(&root, &files), Vec::<String>::new());
}
