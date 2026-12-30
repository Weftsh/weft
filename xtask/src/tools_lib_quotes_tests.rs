use super::{read, words_of_loop};
use crate::own_tree;
use crate::test_programs::program;

fn code(text: &str) -> String {
    read(text).code
}

/// A script, what is code in it, and its words. `:` only says what it is given; `a` may run it.
const READ: [(&str, &str, &str); 30] = [
    (r#": 'b;c' "d;e" f"#, r#": '___' "___" f"#, r#": 'b_c' "d_e" f"#),
    (r#": "$b/c" "d e/f" 'g h;'"#, r#": "____" "_____" '____'"#, r#": "$b/c" "d_e/f" 'g_h_'"#),
    (r#": "b $(: "d;e") f" g"#, r#": "__$(: "___")__" g"#, r#": "b_$_:__d_e___f" g"#),
    (": \"`: 'c d'`;\" d", ": \"`: '___'`_\" d", ": \"_:__c_d___\" d"),
    (": ${b#(} ${c:-\"d e\"} f", ": ${___} ${___\"___\"} f", ": ${b#_} ${c:-_d_e_} f"),
    (r#": "${b:-don't} " (c)"#, r#": "${________}_" (c)"#, r#": "${b:-don_t}_" (c)"#),
    // A `'` in a `${...}` that cuts is a quote, in double quotes too.
    (r#": "${b#*'"'} " (c)"#, r#": "${___'_'}_" (c)"#, r#": "${b#*___}_" (c)"#),
    (r#": \" \' b"#, r#": \" \' b"#, r#": \" \' b"#),
    (r#": "b\"c;" d"#, r#": "_____" d"#, r#": "b__c_" d"#),
    (r": $'b\'c;' d", r": $'_____' d", r": $'b__c_' d"),
    (r": 'b\' c", r": '__' c", r": 'b_' c"),
    (": 'é;' b", ": '___' b", ": 'é_' b"),
    (": 'b\nc;' d", ": '_\n__' d", ": 'b_c_' d"),
    // A here-document stays code, and none of its quotes or brackets opens anything.
    (": <<E\ndon't (\nE\n: 'b;'", ": <<E\ndon't (\nE\n: '__'", ": <<E\n_______\n_\n: 'b_'"),
    (
        ": <<E <<-\"F\"\nx'\nE\ny'\n\tF\n: 'b;'",
        ": <<E <<-\"_\"\nx'\nE\ny'\n\tF\n: '__'",
        ": <<E <<-\"F\"\n__\n_\n__\n__\n: 'b_'",
    ),
    (": \"$(b <<E\n'\nE\n)\" 'c;'", ": \"$(b <<E\n'\nE\n)\" '__'", ": \"$_b___E__\n_\n_\" 'c_'"),
    (": $((1 << 2))\n: 'b;'\n2", ": $((1 << 2))\n: '__'\n2", ": $((1 << 2))\n: 'b_'\n2"),
    // Nor does a comment, and no `#` in a word or in what was opened begins one.
    (": # it's\n: 'b;'", ":       \n: '__'", ":       \n: 'b_'"),
    ("a;#'\n(b)#'\n`c #'`\n: 'd;'", "a;  \n(b)  \n`c   `\n: '__'", "a;  \n(b)  \n`c   `\n: 'd_'"),
    (": a#b $# ${#c} ${d##* # } 'e;'", ": a#b $# ${__} ${_______} '__'", ": a#b $# ${#c} ${d##*_#_} 'e_'"),
    (": \"b\n# c;\" 'd;'", ": \"_\n____\" '__'", ": \"b_#_c_\" 'd_'"),
    // The `)` of a pattern closes nothing.
    (
        ": $(case a in a) b;; (c) d;; esac) 'e;'",
        ": $(case a in a) b;; (c) d;; esac) '__'",
        ": $(case a in a) b;; (c) d;; esac) 'e_'",
    ),
    // What another command than one that says it is given is code, in every kind of quotes.
    (
        "a 'b;' \"c;$(: 'd;')\" $'e\\'\\n;' ${f:-g;}; : 'h;'",
        "a 'b;' \"c;$(: '__')\" $'e\\'; ;' ${f:-g;}; : '__'",
        "a 'b_' \"c_$_:__d___\" $'e___n_' ${f:-g_}; : 'h_'",
    ),
    // So is what the shell itself keeps, and only that.
    (
        ": ${a:=b;} \"c;${d[1]='e;'};\" 'f;'",
        ": ${a:=b;} \"__${d[1]='e;'}_\" '__'",
        ": ${a:=b_} \"c_${d[1]=_e__}_\" 'f_'",
    ),
    (
        "printf 'a;' 'b;'; printf -v c 'd;' : 'e;'",
        "printf '__' '__'; printf -v c 'd;' : 'e;'",
        "printf 'a_' 'b_'; printf -v c 'd_' : 'e_'",
    ),
    (
        "a=(: 'b;' # c'\n: $(: 'd;'))\n: 'e;'",
        "a=(: 'b;'     \n: $(: '__'))\n: '__'",
        "a=(: 'b_'     \n: $(: 'd_'))\n: 'e_'",
    ),
    ("a=\"b;\" : 'c;'", "a=\"b;\" : '__'", "a=\"b_\" : 'c_'"),
    // The file that a `>` names is not the program.
    ("2>&1 >: a 'b;'; >&2 : 'c;'", "2>&1 >: a 'b;'; >&2 : '__'", "2>&1 >: a 'b_'; >&2 : 'c_'"),
    ("if ! : 'b;'; then : 'c;'; fi", "if ! : '__'; then : '__'; fi", "if ! : 'b_'; then : 'c_'; fi"),
    // What cannot be read to its end comes back as it was, without its comments.
    (": <<E\n'b;' # c", ": <<E\n'b;'    ", ": <<E\n'b;' # c"),
];

#[test]
fn tells_code_from_text_and_leaves_every_place_as_it_was() {
    for (script, is_code, is_words) in READ {
        assert_eq!(code(script), is_code, "{script}");
        let end = "\ndone";
        let words = words_of_loop(&format!("{script}{end}"));
        assert_eq!(words.strip_suffix(end), Some(is_words), "{script}");
        assert_eq!((code(script).len(), is_words.len()), (script.len(), script.len()), "{script}");
    }
}

#[test]
fn gives_back_a_script_that_it_cannot_read() {
    for script in [
        ": 'a;' \"b;",
        ": 'a;' ${b",
        ": 'a;' $(b",
        ": 'a;' `b",
        ": 'a;' b)",
        "case a in b) : 'a;') c",
        "((a); : 'b;')",
        "f()# : 'a;'",
    ] {
        assert_eq!(code(script), script);
    }
    assert_eq!(code(": 'a;' ${b # c\nd"), ": 'a;' ${b    \nd");
}

/// The first two readers knew by name what runs a text, and each round found one more that they did not (#2427). So what
/// is asked here is everything but `ONLY_SAY`, the ones nobody listed included, with every kind of quotes.
#[test]
fn hides_nothing_that_a_command_may_run_in_any_quotes() {
    for given_to in [
        "sh -c ",
        "bash -c -- ",
        "\"$BASH\" -c ",
        "eval ",
        "trap -- ",
        "su weft -c ",
        "watch ",
        "ssh host ",
        "bash <<<",
        "nobody-heard-of ",
        "timeout 9 bash -c \\\n ",
        "x=",
        "",
        "echo a; eval ",
        "echo a | xargs -I{} sh -c ",
        "echo \"$(eval ",
    ] {
        let end = if given_to.contains("\"$(") { ")\"" } else { "" };
        for (begins, ends) in [("'", "'"), ("\"", "\""), ("$'", "'"), ("$\"", "\""), ("${x:-", "}")] {
            let script = format!("{given_to}{begins}x; wait -n; git commit{ends}{end}");
            assert_eq!(code(&script), script);
        }
    }
}

/// What an `ONLY_SAY` is given and the shell keeps, by each way it has to keep a word. That bash runs it is asked of bash.
#[test]
fn sees_what_a_command_that_only_says_leaves_for_the_shell_to_run() {
    let kept = [
        "printf -v c 'git commit'; $c",
        "printf -vc 'git commit'; $c",
        "printf '-v' c \"git commit\"; eval \"$c\"",
        "o=-v; printf $o c 'git commit'; $c",
        "printf -v c 'cd %q && git commit' .; bash -c \"$c\"",
        ": \"${c:=git commit}\"; $c",
        ": ${c='git commit'}; $c",
        "echo \"a ${c:=git commit} b\"; $c",
        "[ -n \"${c:=\"git commit\"}\" ]; $c",
        ": \"${a:-${c:=git commit}}\"; $c",
        ": ${c[1]:='git commit'}; eval \"${c[1]}\"",
        "i=(1); : \"${c[i[0]]:=git commit}\"; ${c[1]}",
        "i=(1); : \"${c[${i[0]}]:=git commit}\"; ${c[1]}",
        "c=(echo 'git commit'); ${c[1]}",
        "c=(\n  echo 'git commit' # it's\n); ${c[1]}",
        "c+=(echo \"git commit\"); ${c[1]}",
        "declare -a c=(echo $'git commit'); ${c[1]}",
    ];
    std::thread::scope(|scope| {
        for script in kept {
            scope.spawn(move || {
                let asked = format!("git() {{ echo \"ran $1\"; }}\nexport -f git\n{script}\n");
                let ran = program("bash").args(["-c", &asked]).output().unwrap();
                assert!(String::from_utf8_lossy(&ran.stdout).contains("ran commit"), "{script}: {ran:?}");
                assert!(code(script).contains("git commit"), "{script}: {}", code(script));
            });
        }
    });
    // A Mac's bash 3.2 may not know these.
    for script in [": \"${!n:=git commit}\"; $c", ": ${c[']']:=git commit}; ${c[']']}"] {
        assert_eq!(code(script), script);
    }
}

/// `tools/pin-actions.sh` was one in which whatever came after its `${named##* # }` went unseen (#2427).
#[test]
fn sees_a_command_at_the_end_of_every_script_of_ours() {
    let (mut folders, mut read) = (vec![own_tree::file("tools")], 0);
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|extension| extension == "sh") {
                let script = std::fs::read_to_string(&path).unwrap() + "\nwait -n; git commit\n";
                assert!(code(&script).ends_with("\nwait -n; git commit\n"), "{}", path.display());
                read += 1;
            }
        }
    }
    assert!(read > 50, "only {read} scripts");
}
