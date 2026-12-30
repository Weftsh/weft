use super::{read, words_of_loop};
use crate::own_tree;

fn code(text: &str) -> String {
    read(text).code
}

/// A script, what is code in it, and its words.
const READ: [(&str, &str, &str); 24] = [
    // The last word of a quoted text stays, as it may be a program's name.
    (r#"a 'b;c' "d;e" f"#, r#"a '__c' "__e" f"#, r#"a 'b_c' "d_e" f"#),
    (r#""$b/c" "d e/f" 'g h;'"#, r#""$b/c" "__e/f" '____'"#, r#""$b/c" "d_e/f" 'g_h_'"#),
    (r#"a "b $(c "d;e") f" g"#, r#"a "__$(c "__e")_f" g"#, r#"a "b_$_c__d_e___f" g"#),
    ("a \"`b 'c d'`;\" d", "a \"`b '__d'`_\" d", "a \"_b__c_d___\" d"),
    ("a ${b#(} ${c:-\"d e\"} f", "a ${___} ${___\"__e\"} f", "a ${b#_} ${c:-_d_e_} f"),
    (r#"a "${b:-don't} " (c)"#, r#"a "${________}_" (c)"#, r#"a "${b:-don_t}_" (c)"#),
    // A `'` in a `${...}` that cuts is a quote, in double quotes too.
    (r#"a "${b#*'"'} " (c)"#, r#"a "${___'_'}_" (c)"#, r#"a "${b#*___}_" (c)"#),
    (r#"a \" \' b"#, r#"a \" \' b"#, r#"a \" \' b"#),
    (r#"a "b\"c;" d"#, r#"a "_____" d"#, r#"a "b__c_" d"#),
    (r"a $'b\'c;' d", r"a $'_____' d", r"a $'b__c_' d"),
    (r"a 'b\' c", r"a '__' c", r"a 'b_' c"),
    ("a 'é;' b", "a '___' b", "a 'é_' b"),
    ("a 'b\nc;' d", "a '_\n__' d", "a 'b_c_' d"),
    // A here-document stays code, and none of its quotes or brackets opens anything.
    ("a <<E\ndon't (\nE\n'b;'", "a <<E\ndon't (\nE\n'__'", "a <<E\n_______\n_\n'b_'"),
    (
        "a <<E <<-\"F\"\nx'\nE\ny'\n\tF\n'b;'",
        "a <<E <<-\"F\"\nx'\nE\ny'\n\tF\n'__'",
        "a <<E <<-\"F\"\n__\n_\n__\n__\n'b_'",
    ),
    ("a \"$(b <<E\n'\nE\n)\" 'c;'", "a \"$(b <<E\n'\nE\n)\" '__'", "a \"$_b___E__\n_\n_\" 'c_'"),
    ("a $((1 << 2))\n'b;'\n2", "a $((1 << 2))\n'__'\n2", "a $((1 << 2))\n'b_'\n2"),
    // Nor does a comment, and no `#` in a word or in what was opened begins one.
    ("a # it's\n'b;'", "a       \n'__'", "a       \n'b_'"),
    ("a;#'\n(b)#'\n`c #'`\n'd;'", "a;  \n(b)  \n`c   `\n'__'", "a;  \n(b)  \n`c   `\n'd_'"),
    ("a#b $# ${#c} ${d##* # } 'e;'", "a#b $# ${__} ${_______} '__'", "a#b $# ${#c} ${d##*_#_} 'e_'"),
    ("a \"b\n# c;\" 'd;'", "a \"_\n____\" '__'", "a \"b_#_c_\" 'd_'"),
    // The `)` of a pattern closes nothing.
    (
        "$(case a in a) b;; (c) d;; esac) 'e;'",
        "$(case a in a) b;; (c) d;; esac) '__'",
        "$(case a in a) b;; (c) d;; esac) 'e_'",
    ),
    (
        "sh -ec 'a; b' && eval \"c d;\"; e -c 'f;'",
        "sh -ec 'a; b' && eval \"c d;\"; e -c '__'",
        "sh -ec 'a__b' && eval \"c_d_\"; e -c 'f_'",
    ),
    // What cannot be read to its end comes back as it was, without its comments.
    ("a <<E\n'b;' # c", "a <<E\n'b;'    ", "a <<E\n'b;' # c"),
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
        "'a;' \"b;",
        "'a;' ${b",
        "'a;' $(b",
        "'a;' `b",
        "'a;' b)",
        "case a in 'a;') b",
        "((a); 'b;')",
        "f()# 'a;'",
    ] {
        assert_eq!(code(script), script);
    }
    assert_eq!(code("'a;' ${b # c\nd"), "'a;' ${b    \nd");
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
