use super::{code, words};

/// A script, what is code in it, and its words.
const READ: [(&str, &str, &str); 17] = [
    (r#"a 'b;c' "d;e" f"#, r#"a '___' "___" f"#, r#"a 'b_c' "d_e" f"#),
    (r#"a "b $(c "d;e") f" g"#, r#"a "__$(c "___")__" g"#, r#"a "b_$_c__d_e___f" g"#),
    ("a \"`b 'c'`\" d", "a \"`b '_'`\" d", "a \"_b__c__\" d"),
    ("a ${b#(} ${c:-\"d e\"} f", "a ${___} ${___\"___\"} f", "a ${b#_} ${c:-_d_e_} f"),
    (r#"a "${b:-don't}" (c)"#, r#"a "${________}" (c)"#, r#"a "${b:-don_t}" (c)"#),
    (r#"a \" \' b"#, r#"a \" \' b"#, r#"a \" \' b"#),
    (r#"a "b\"c" d"#, r#"a "____" d"#, r#"a "b__c" d"#),
    (r"a $'b\'c' d", r"a $'____' d", r"a $'b__c' d"),
    (r"a 'b\' c", r"a '__' c", r"a 'b_' c"),
    ("a 'é' b", "a '__' b", "a 'é' b"),
    ("a 'b\nc' d", "a '_\n_' d", "a 'b_c' d"),
    // A here-document stays code, and none of its quotes or brackets opens anything.
    ("a <<E\ndon't (\nE\n'b'", "a <<E\ndon't (\nE\n'_'", "a <<E\n_______\n_\n'b'"),
    (
        "a <<E <<-\"F\"\nx'\nE\ny'\n\tF\n'b'",
        "a <<E <<-\"_\"\nx'\nE\ny'\n\tF\n'_'",
        "a <<E <<-\"F\"\n__\n_\n__\n__\n'b'",
    ),
    ("a \"$(b <<E\n'\nE\n)\" 'c'", "a \"$(b <<E\n'\nE\n)\" '_'", "a \"$_b___E__\n_\n_\" 'c'"),
    ("a $((1 << 2))\n'b'\n2", "a $((1 << 2))\n'_'\n2", "a $((1 << 2))\n'b'\n2"),
    // Nor does one that nothing ends hide what comes after it.
    ("a <<E\n'b'", "a <<E\n'_'", "a <<E\n'b'"),
    (
        "sh -ec 'a; b' && eval \"c d\"; e -c 'f'",
        "sh -ec 'a; b' && eval \"c d\"; e -c '_'",
        "sh -ec 'a__b' && eval \"c_d\"; e -c 'f'",
    ),
];

#[test]
fn tells_code_from_text_and_leaves_every_place_as_it_was() {
    for (script, is_code, is_words) in READ {
        assert_eq!(code(script, ""), is_code, "{script}");
        assert_eq!(words(script), is_words, "{script}");
        assert_eq!((code(script, "").len(), words(script).len()), (script.len(), script.len()), "{script}");
    }
}
