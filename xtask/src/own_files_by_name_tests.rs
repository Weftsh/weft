use super::shape;
use crate::temp_folder::TempFolder;

/// What git tracks beside the script that is read.
const TRACKED: [&str; 7] = [
    "specs/tla/CloudLimit.tla",
    "tools/conformance/sources.tsv",
    "tools/conformance/deployed.txt",
    "crates/adapters/toolchains/src/zola.sums",
    ".cargo/config.toml",
    "tools/lib/moto.sh",
    "tools/check-specs.sh",
];

fn found_in(file: &str, text: &str) -> Vec<String> {
    let root = TempFolder::new("own-files-by-name");
    let path = root.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
    let files: Vec<String> = TRACKED.into_iter().chain([file]).map(str::to_owned).collect();
    shape(&root, &files)
}

/// `check-specs.sh`, `conformance-test.sh` (two) and `program-pins.sh` before #1478: with one of these left set, the check
/// passed on another file.
#[test]
fn refuses_the_lines_that_took_another_file_for_the_repositorys() {
    for (line, name, path) in [
        (r#"specs="${WEFT_SPECS:-$root/specs/tla}""#, "WEFT_SPECS", "specs/tla"),
        (
            "SOURCES=${CONFORMANCE_SOURCES:-$ROOT/tools/conformance/sources.tsv}",
            "CONFORMANCE_SOURCES",
            "tools/conformance/sources.tsv",
        ),
        (
            "DEPLOYED=${CONFORMANCE_DEPLOYED:-$ROOT/tools/conformance/deployed.txt}",
            "CONFORMANCE_DEPLOYED",
            "tools/conformance/deployed.txt",
        ),
        (
            "sums_file=${WEFT_PINS_SUMS:-$here/crates/adapters/toolchains/src/zola.sums}",
            "WEFT_PINS_SUMS",
            "crates/adapters/toolchains/src/zola.sums",
        ),
    ] {
        let found = found_in("tools/a.sh", &format!("set -eu\n{line}\n"));
        assert_eq!(
            found,
            [format!(
                "tools/a.sh:2: `{name}` left set in a shell puts another file in place of `{path}` for every run, and \
                 the check passes on it. Name the path itself, and take another one as an option (`--try <file>`)"
            )],
            "{line}"
        );
    }
}

/// What the review of #1511 passed: most scripts that set `here` set it to their own folder, not to the repository's.
#[test]
fn refuses_a_path_from_the_scripts_own_folder() {
    for (line, path) in [
        ("${PROBE:-$here/moto.sh}", "tools/lib/moto.sh"),
        ("${PROBE:-${here}/moto.sh}", "tools/lib/moto.sh"),
        (r#"${PROBE:-"$here"/moto.sh}"#, "tools/lib/moto.sh"),
        ("${PROBE:-$here/../check-specs.sh}", "tools/check-specs.sh"),
        ("${PROBE:-$here/../../specs/tla/}", "specs/tla"),
        (r#"${PROBE:-$(dirname "$0")/moto.sh}"#, "tools/lib/moto.sh"),
        ("${PROBE:-$(dirname $0)/../check-specs.sh}", "tools/check-specs.sh"),
        (r#"${PROBE:-$(dirname "${BASH_SOURCE[0]}")/moto.sh}"#, "tools/lib/moto.sh"),
        (r#"probe="$here/moto.sh"; x=${PROBE:-$probe}"#, "tools/lib/moto.sh"),
        (r#"probe=$(dirname "$0")/moto.sh; x=${PROBE:-$probe}"#, "tools/lib/moto.sh"),
        (r#"probe="$(dirname "$0")/moto.sh"; x=${PROBE:-$probe}"#, "tools/lib/moto.sh"),
    ] {
        let found = found_in("tools/lib/a.sh", &format!("set -eu\n{line}\n"));
        assert_eq!(
            found,
            [format!(
                "tools/lib/a.sh:2: `PROBE` left set in a shell puts another file in place of `{path}` for every run, \
                 and the check passes on it. Name the path itself, and take another one as an option (`--try <file>`)"
            )],
            "{line}"
        );
    }
}

/// One that git does not track, one above the repository, and the repository's folder itself, as `$root` is.
#[test]
fn takes_what_is_not_the_repositorys_from_the_scripts_own_folder() {
    for line in [
        "${PROBE:-$here/gone.sh}",
        "${PROBE:-$here/../../target/x}",
        "${PROBE:-$here/../../../tools/lib/moto.sh}",
        "${PROBE:-$here/../..}",
        r#"${PROBE:-$(dirname "$1")/moto.sh}"#,
    ] {
        assert_eq!(found_in("tools/lib/a.sh", &format!("{line}\n")), [""; 0], "{line}");
    }
}

/// `check-specs.sh` line 103 as #1478 left it, and the ways to write the same.
#[test]
fn refuses_a_default_that_is_a_variable_set_to_such_a_path_further_up() {
    for (set, default) in [
        (r#"specs="$root/specs/tla""#, r#"  specs="${WEFT_SPECS:-$specs}" # never for the gate"#),
        ("  local specs=$root/specs/tla jar=x", "x=${WEFT_SPECS-${specs}}"),
        ("a=1; specs='specs/tla'; b=2", r#"x=${WEFT_SPECS:="$specs"}"#),
    ] {
        let found = found_in("tools/a.sh", &format!("{set}\n{default}\n"));
        assert_eq!(found.len(), 1, "{set} {default}: {found:?}");
        assert!(found[0].starts_with("tools/a.sh:2: `WEFT_SPECS` left set"), "{found:?}");
        assert!(found[0].contains("in place of `specs/tla`"), "{found:?}");
    }
    // Set further down, or to something else: not the repository's.
    assert_eq!(found_in("tools/a.sh", "x=${WEFT_SPECS:-$specs}\nspecs=$root/specs/tla\n"), [""; 0]);
    assert_eq!(found_in("tools/a.sh", "specs=$(mktemp -d)\nx=${WEFT_SPECS:-$specs}\n"), [""; 0]);
}

#[test]
fn refuses_it_however_the_default_is_written() {
    for default in [
        "${A:-specs/tla}",
        "${A-specs/tla}",
        "${A:=specs/tla}",
        "${A=specs/tla}",
        "${A:-./specs/tla/}",
        "${A:-$root/specs/tla}",
        "${A:-${root}/specs/tla}",
        "${A:-${ROOT}/specs/tla}",
        "${A:-${here}/specs/tla}",
        r#"${A:-"$root/specs/tla"}"#,
        r#"${A:-"$root"/specs/tla}"#,
        "${A:-'specs/tla/CloudLimit.tla'}",
        "${OTHER:-${A:-$root/specs/tla}}",
        "${OTHER:-/tmp}/${A:-$root/specs/tla}",
    ] {
        let found = found_in("tools/a.sh", &format!("cd \"{default}\"\n"));
        assert_eq!(found.len(), 1, "{default}: {found:?}");
        assert!(found[0].contains("`A` left set"), "{default}: {found:?}");
    }
}

/// The last ones are of `gates.sh`, whose `$HOME/.cargo` is not the repository's, and of `verify-live.sh`.
#[test]
fn takes_every_other_default() {
    for line in [
        "SOURCES=$ROOT/tools/conformance/sources.tsv",
        "U=${WEFT_CONFORMANCE_DIR:-$ROOT/target/conformance}",
        "[ -n \"${WEFT_PINS_RELEASES:-}\" ]",
        "x=${A-}; y=${A:-$root}; z=${A:-./}",
        "x=${A:-specs/tl}; y=${A:-specs/tla/Gone.tla}; z=${A:-/specs/tla}",
        "# specs=\"${WEFT_SPECS:-$root/specs/tla}\"",
        "x=1 # as ${WEFT_SPECS:-$root/specs/tla} did",
        "specs=${1:-$root/specs/tla}; for a in ${specs:-specs/tla}; do :; done",
        "x=${A:+specs/tla}; y=${A:?specs/tla}; z=${A%specs/tla}",
        ". \"${CARGO_HOME:-$HOME/.cargo}/env\"",
        "SITE_URL=\"${SITE_URL:-https://weft.sh}\"",
    ] {
        assert_eq!(found_in("tools/a.sh", &format!("{line}\n")), [""; 0], "{line}");
    }
}

#[test]
fn reads_scripts_hooks_and_the_steps_of_workflows_and_actions() {
    let step = "      - run: |\n          ls ${A:-specs/tla}\n";
    for file in
        ["install/a.sh", ".githooks/pre-commit", ".github/workflows/a.yml", ".github/actions/walk/action.yml"]
    {
        let found = found_in(file, step);
        assert_eq!(found.len(), 1, "{file}: {found:?}");
        assert!(found[0].starts_with(&format!("{file}:2: ")), "{found:?}");
    }
    for file in ["docs/a.md", "tools/a.py", "xtask/src/a.rs"] {
        assert_eq!(found_in(file, step), [""; 0], "{file}");
    }
}
