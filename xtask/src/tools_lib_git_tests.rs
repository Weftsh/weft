use std::path::Path;

use super::FORGETS;
use crate::tools_lib::quotes;

fn refused(rel: &str, text: &str) -> Option<String> {
    super::refused(rel, &quotes::read(text))
}

use crate::own_tree;
use crate::temp_folder::TempFolder;
use crate::test_programs::program;

/// What writes to a repository, in the ways our scripts say it. The last is `tools/e2e/repos.sh`'s own, which put its
/// "v1" on its caller's branch (#1550).
const WRITES: [&str; 17] = [
    "git init -q",
    r#"git -C "$a b/c" init"#,
    r#"git -c user.name=x -c user.email="a b" commit -qm x"#,
    "x && git clone a b",
    r#"v=$(git -C "$1" add -A)"#,
    r#"commit() { git -C "$1" add -A; }"#,
    "git --git-dir=x add .",
    r#"git --git-dir "$x" add ."#,
    r#"git -C "$d" --work-tree "$d/a b" commit -m x"#,
    "git --namespace \\\n  x --no-pager clone a b",
    "git --exec-path=x --config-env user.name=WHO commit -qm x",
    "git -C x worktree add y",
    "git \\\n  -C \"$x\" commit",
    r#"git -C "$(dirname "$0")/x" read-tree HEAD"#,
    "git -C $(cd x && pwd) update-index --refresh",
    r#"made=$(git commit-tree "$tree" -m x)"#,
    r#"commit() { git -C "$1" add -A && git -C "$1" -c user.name=e2e -c user.email=e2e@example.com commit -qm "$2"; }"#,
];

#[test]
fn refuses_what_writes_to_a_repository_before_the_callers_is_forgotten() {
    for line in WRITES {
        let problem = refused("tools/a.sh", &format!("set -eu\n{line}\n")).expect(line);
        assert!(problem.starts_with("tools/a.sh:2: "), "{line}: {problem}");
        for says in ["a hook", "`git rebase -x`", "the caller's repository", "under `set -...`"] {
            assert!(problem.contains(says), "{line}: {problem}");
        }
        assert!(problem.ends_with(&format!("\n    # shellcheck disable=SC2046\n    {FORGETS}")), "{problem}");

        assert_eq!(refused("tools/a.sh", &format!("set -eu\n{FORGETS}\n{line}\n")), None, "{line}");
        let below = refused("tools/a.sh", &format!("set -eu\n{line}\n{FORGETS}\n"));
        assert!(below.is_some_and(|problem| problem.starts_with("tools/a.sh:2: ")), "{line}");
        assert_eq!(refused("tools/lib/a_test.sh", line), None, "{line}");
    }
}

#[test]
fn lets_by_what_only_reads_or_is_no_command() {
    let others = [
        "git log",
        "git config --add x y",
        "git -C x worktree list",
        "git -C x commit-graph verify",
        "git log\nadd x",
        "legit add x",
        r#"ls "$R/work.git" add"#,
    ];
    for line in others {
        assert_eq!(refused("tools/a.sh", line), None, "{line}");
    }
}

#[test]
fn lets_by_what_only_names_a_write() {
    for line in [
        r#"echo "run git commit""#,
        "echo 'then: git add -A'",
        r#"say "$(date): git clone failed""#,
        "echo \"next:\n  git commit -m x\"",
        r#"echo "${1:-git init}""#,
        r"printf '%s: run git commit\n' a >&2",
        r#">&2 echo "run git commit""#,
        r#"LC_ALL=C grep -q 'git commit' "$tmp/calls""#,
        r#"[ "$said" = "run git commit" ] || fail "no git commit""#,
    ] {
        assert_eq!(refused("tools/a.sh", line), None, "{line}");
    }
}

#[test]
fn refuses_a_write_that_quotes_stand_around_or_before() {
    for line in [
        "x=$(git commit)",
        r#"x="$(git commit)""#,
        r#"echo "made $(git -C "$a b" commit -m "x y")""#,
        r#"echo "don't"; git commit"#,
        "cat <<EOF\ndon't\nEOF\ngit commit",
        "bash -c 'cd x && git commit'",
        "trap 'git commit' EXIT",
        "trap -- 'git commit' EXIT",
        "\"$BASH\" -c \"git commit -m x\"",
        "bash -c $'git commit -m x'",
        "sh -c $'cd /tmp && git commit -m x'",
        r"eval $'cd x\ngit add -A'",
        r"eval $'cd x\n\tgit add \'a b\''",
        "trap $'git commit -m x' EXIT",
        "watch 'git commit -m x'",
        "ssh host 'git commit -m x'",
        "x='git commit -m x'; $x",
        "printf -v cmd 'cd %q && git commit -m x' \"$d\"",
        "printf -v c 'git commit -m x'; eval \"$c\"",
        ": \"${CMD:=git commit -m x}\"; $CMD",
        "echo \"${cmd:=git commit -m x}\"",
        "c=(echo 'git commit -m x'); \"${c[@]:1}\"",
        // As `tools/pin-actions.sh` has it.
        "version=${named##* # }\ngit commit -m x",
        "x=\"a\nb.\" # don't\ngit commit",
    ] {
        let problem = refused("tools/a.sh", line).expect(line);
        assert!(problem.starts_with(&format!("tools/a.sh:{}: ", line.lines().count())), "{line}: {problem}");
        let quoted = format!("echo \"\n{FORGETS}\n\"\n{line}");
        assert!(refused("tools/a.sh", &quoted).is_some(), "{quoted}");
    }
}

#[test]
fn refuses_a_write_that_a_shell_is_given_on_the_next_line() {
    let problem = refused("tools/a.sh", "timeout 60 bash -c \\\n  'git add -A && git commit -m x'").unwrap();
    assert!(problem.starts_with("tools/a.sh:2: "), "{problem}");
}

/// As `cargo xtask check` asks: of every folder below `tools/`, without the comments.
#[test]
fn is_asked_of_every_script_under_tools_without_its_comments() {
    let root = TempFolder::new("writes");
    for folder in ["tools/lib", "tools/factory", "tools/e2e/deep"] {
        std::fs::create_dir_all(root.join(folder)).unwrap();
    }
    std::fs::write(root.join("tools/e2e/deep/reads.sh"), "# git init\ngit log # git init\n").unwrap();
    std::fs::write(root.join("tools/told.sh"), format!("{FORGETS} # git's own\ngit init\n")).unwrap();
    assert_eq!(super::super::shape(&root), Vec::<String>::new());

    std::fs::write(root.join("tools/e2e/deep/writes.sh"), format!("# {FORGETS}\n\ngit init\n")).unwrap();
    let found = super::super::shape(&root);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("tools/e2e/deep/writes.sh:3: "), "{found:?}");
}

/// What `git args` prints in `folder`, whatever repository the test's own caller names.
fn git(folder: &Path, args: &[&str]) -> String {
    let who = ["-c", "user.name=a", "-c", "user.email=a@example.com", "-c", "commit.gpgsign=false"];
    let ran = program("git").arg("-C").arg(folder).args(who).args(args).output().unwrap();
    assert!(ran.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ran.stderr));
    String::from_utf8_lossy(&ran.stdout).into_owned()
}

/// The script as a commit hook starts it, of a repository made for this.
#[test]
fn repos_sh_leaves_the_repository_of_the_hook_that_starts_it_alone() {
    let (callers, made) = (TempFolder::new("callers"), TempFolder::new("repos"));
    git(&callers, &["init", "--quiet"]);
    for (name, then) in [("x", &["commit", "--quiet", "-m", "ours"][..]), ("y", &["status"][..])] {
        std::fs::write(callers.join(name), name).unwrap();
        git(&callers, &["add", name]);
        git(&callers, then);
    }
    let state =
        || (git(&callers, &["log", "--all", "--format=%H %s"]), git(&callers, &["ls-files", "--stage"]));
    let before = state();
    let ran = program("bash")
        .arg(own_tree::file("tools/e2e/repos.sh"))
        .envs([("GIT_DIR", callers.join(".git")), ("GIT_INDEX_FILE", callers.join(".git/index"))])
        .env("WEFT_E2E", made.as_os_str())
        .output()
        .unwrap();
    let said = [ran.stdout, ran.stderr].map(|said| String::from_utf8_lossy(&said).into_owned()).concat();
    assert_eq!(state(), before, "the caller's repository was written to: {said}");
    assert!(ran.status.success(), "{said}");
    assert_eq!(git(&made.join("git/acme/site.git"), &["log", "--format=%s"]), "v1\n");
}
