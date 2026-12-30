//! For tests alone: holds a check that reads whole shell scripts to bash itself. Each script is run in a bash of its own,
//! and the check has to refuse exactly those in which bash ran the program it looks for. Examples written by hand lack
//! what the check's reader does not know either: two readers of #2427 passed theirs and let by what bash runs. A check
//! that reads one line is compared as in `e2e_env_bash_tests.rs`.

use std::collections::BTreeMap;

use crate::temp_folder::TempFolder;
use crate::test_programs::program;

/// A check of whole scripts that is compared with bash.
pub(crate) struct Check<'a> {
    /// The program it looks for. Another of that name answers here, and only notes that it ran.
    pub(crate) program: &'a str,
    /// The file to mend when it reads a script otherwise than bash.
    pub(crate) reader: &'a str,
    /// The scripts it reads otherwise, and why that may stand. It only shrinks: one the two agree on is a problem.
    pub(crate) known: &'a [(&'a str, &'a str)],
    /// The scripts that a Mac's bash 3.2 cannot read, though a newer one runs them: left out where `bash -n` refuses them.
    pub(crate) newer: &'a [&'a str],
}

/// What bash did with a script.
#[derive(Clone, Copy, PartialEq)]
enum Did {
    Ran,
    RanNothing,
    CannotRead,
}

impl Check<'_> {
    /// What is wrong with the check, which `refuses` a script or lets it by, by each of `scripts` that shows it.
    pub(crate) fn problems(&self, scripts: &[&str], refuses: impl Fn(&str) -> bool) -> Vec<String> {
        let mut known: BTreeMap<&str, &str> = self.known.iter().copied().collect();
        let mut problems = Vec::new();
        for (script, did) in scripts.iter().zip(self.asked(scripts)) {
            // On one line each, as it would stand in a `$'...'`.
            let shown = script.replace('\n', "\\n");
            let (bash, ran) = match did {
                Did::Ran => ("ran", true),
                Did::RanNothing => ("did not run", false),
                Did::CannotRead => {
                    known.remove(script);
                    if !self.newer.contains(script) {
                        problems.push(format!(
                            "`{shown}`: `bash -n` cannot read it, so it says nothing: mend it"
                        ));
                    }
                    continue;
                }
            };
            let refused = refuses(script);
            if refused != ran && known.remove(script).is_none() {
                let check = if refused { "refused it" } else { "let it by" };
                problems.push(format!(
                    "`{shown}`: bash {bash} `{}`, the check {check}: mend {}, not the list of what is known",
                    self.program, self.reader
                ));
            }
        }
        problems.extend(known.keys().map(|script| {
            format!("`{script}`: bash and the check agree on it now, or it is not asked: take it out of what is known")
        }));
        problems
    }

    /// What bash did with each of `scripts`. They start in a folder of their own, where here-documents go too.
    fn asked(&self, scripts: &[&str]) -> Vec<Did> {
        let root = TempFolder::new("asks-bash");
        for folder in ["asked", "bin", "ran", "tmp", "unread", "work"] {
            std::fs::create_dir(root.join(folder)).unwrap();
        }
        for (at, script) in scripts.iter().enumerate() {
            std::fs::write(root.join(format!("asked/{at}")), script).unwrap();
        }
        // Bash writes the program: one that this process writes may still be open in another thread's child.
        let each = r#"
            printf '#!/bin/sh\n: > "$RAN"\n' > "bin/$1" && chmod +x "bin/$1" && root=$PWD && cd work || exit 1
            unset BASH_ENV ENV
            export PATH=$root/bin:$PATH TMPDIR=$root/tmp
            for ((at = 0; at < $2; at++)); do
                if "$BASH" -n "$root/asked/$at" 2>/dev/null; then
                    RAN=$root/ran/$at "$BASH" "$root/asked/$at" </dev/null >/dev/null 2>&1
                else
                    : > "$root/unread/$at"
                fi
            done
            echo "asked $at"
        "#;
        let count = scripts.len().to_string();
        let ran = program("bash")
            .args(["-c", each, "bash", self.program, &count])
            .current_dir(&*root)
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&ran.stdout).trim(), format!("asked {count}"), "{ran:?}");
        let did = |at| match (
            root.join(format!("unread/{at}")).exists(),
            root.join(format!("ran/{at}")).exists(),
        ) {
            (true, _) => Did::CannotRead,
            (false, true) => Did::Ran,
            (false, false) => Did::RanNothing,
        };
        (0..scripts.len()).map(did).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::Check;

    const CHECK: Check<'_> = Check { program: "git", reader: "the reader", known: &[], newer: &[] };

    /// A reader that takes every `$'...'` for text, whatever is given it, as that of #2427 did in its second round.
    fn hides_every_escaping_quote(script: &str) -> bool {
        let mut parts = script.split("$'");
        let before = parts.next().unwrap_or_default();
        before.contains("git commit")
            || parts.any(|part| part.split_once('\'').is_some_and(|(_, after)| after.contains("git commit")))
    }

    #[test]
    fn names_each_script_that_a_reader_takes_for_text_and_bash_runs() {
        let scripts =
            ["git commit", "echo $'git commit'", "bash -c $'git commit'", "true\neval $'git commit'"];
        assert_eq!(
            CHECK.problems(&scripts, hides_every_escaping_quote),
            [
                "`bash -c $'git commit'`: bash ran `git`, the check let it by: mend the reader, not the list of what \
                 is known",
                "`true\\neval $'git commit'`: bash ran `git`, the check let it by: mend the reader, not the list of \
                 what is known",
            ]
        );
    }

    #[test]
    fn names_each_script_that_is_refused_though_bash_runs_nothing() {
        let problems = CHECK.problems(&["git commit", "echo git commit"], |_| true);
        assert_eq!(
            problems,
            [
                "`echo git commit`: bash did not run `git`, the check refused it: mend the reader, not the list of what \
              is known"
            ]
        );
    }

    #[test]
    fn what_is_known_may_differ_and_only_as_long_as_it_does() {
        let check = Check { known: &[("eval $'git commit'", "a reason")], ..CHECK };
        assert!(check.problems(&["eval $'git commit'"], hides_every_escaping_quote).is_empty());
        for scripts in [&["eval $'git commit'"][..], &[]] {
            let problems = check.problems(scripts, |_| true);
            assert!(problems.len() == 1 && problems[0].starts_with("`eval $'git commit'`: "), "{problems:?}");
            assert!(problems[0].ends_with("take it out of what is known"), "{problems:?}");
        }
    }

    #[test]
    fn a_script_that_bash_cannot_read_is_left_out_only_where_that_is_said() {
        let script = "git commit; (";
        let problems = CHECK.problems(&[script], |_| true);
        assert!(problems.len() == 1 && problems[0].contains("`bash -n` cannot read it"), "{problems:?}");
        assert!(Check { newer: &[script], ..CHECK }.problems(&[script], |_| false).is_empty());
    }
}
