use super::*;

/// The rule of #55, word for word.
const OF_55: &str = "@import \"tailwindcss\";

/* Button UA reset (WEF-84): strip ButtonFace gray and outset borders before Tailwind / @weft/ui paint. */
button {
  appearance: none;
  -webkit-appearance: none;
  margin: 0;
  background: transparent;
  border: none;
  color: inherit;
  font: inherit;
  cursor: pointer;
}

button:disabled {
  cursor: not-allowed;
}
";

fn names(sheet: &str) -> Vec<String> {
    outside_a_layer(sheet).into_iter().map(|(_, selector)| selector).collect()
}

#[test]
fn refuses_the_button_reset_that_took_the_dashboards_look_away() {
    assert_eq!(outside_a_layer(OF_55), [(4, "button".to_owned()), (15, "button:disabled".to_owned())]);
    let in_a_layer = OF_55.replacen("button {", "@layer base {\nbutton {", 1) + "}\n";
    assert!(names(&in_a_layer).is_empty(), "the same rules in a layer lose to a utility");
}

#[test]
fn lets_the_page_an_animation_and_a_class_of_its_own_stand_in_no_layer() {
    let sheet = ":root { --card: #fff; }
        @theme inline { --color-card: var(--card); }
        @media (prefers-color-scheme: dark) { :root:not(.light), :root[data-x='('] { --card: #000; } }
        @keyframes in { from { opacity: 0 } 50% { opacity: .5 } to { opacity: 1 } }
        @-webkit-keyframes in { from { opacity: 0 } }
        @utility tab { &:hover { color: red } }
        @font-face { font-family: \"a{b\"; src: url(\"a;b\") }
        body, .card, button.quiet:hover, .menu > .row::before { color: red; &:focus { color: blue } }
        :is(.a, .b > .c):hover, button:where(.plain), .sm\\:wide, .\\31 st { color: red }";
    assert!(names(sheet).is_empty(), "{:?}", names(sheet));
}

#[test]
fn finds_an_elements_rule_however_it_is_written() {
    let sheet = "a, .card, input:where([type='a,b'], .c) { color: red }
        @media print { .card button { color: red } }
        @supports (display: grid) { * { margin: 0 } }
        .card { color: red; & > a { color: blue } summary { color: blue } }
        [type=\"checkbox\"]:not(.plain) { border: 0 }
        /* button { */ .menu { color: red }";
    assert_eq!(
        names(sheet),
        [
            "a",
            "input:where([type='a,b'], .c)",
            ".card button",
            "*",
            "& > a",
            "summary",
            "[type=\"checkbox\"]:not(.plain)",
        ]
    );
}

/// What a string, a comment, a backslash or a bare `url(...)` holds is none of the sheet's own marks: read as one, it
/// would hide every rule after it.
#[test]
fn reads_on_after_whatever_a_string_a_comment_or_a_backslash_holds() {
    let holding = [
        r#".quote::before { content: "\""; }"#,
        r".quote::before { content: '\''; }",
        r#".quote::before { content: "\\"; }"#,
        r#".quote::before { content: "\22 {"; }"#,
        r#".quote::before { content: "it's {"; }"#,
        r#".quote::before { content: "/*"; }"#,
        "/* the button's { */",
        "/* a \"quote { */",
        ".quote::before { content: \"one\\\ntwo {\"; }",
        ".quote::before { content: \"one\\\r\ntwo {\"; }",
        ".quote::before { content: 'forgotten\n; }",
        r".a\{ { color: red }",
        r".a\7b { color: red }",
        r#".a\" { color: red }"#,
        ".a { background: url(//cdn.example/*/a.png) }",
        ".a { background: URL( data:x;a,{it's) }",
        ".a { background: url( \")\" ) }",
    ];
    for before in holding {
        let line = before.lines().count() + 1;
        let sheet = format!("{before}\nbutton {{ background: transparent; }}\n");
        assert_eq!(outside_a_layer(&sheet), [(line, "button".to_owned())], "after {before}");
    }
}

#[test]
fn a_bracket_or_a_comma_in_a_quoted_value_is_none_of_the_selectors() {
    for (list, found) in [
        (r#".foo[data-x="("], button"#, vec!["button"]),
        (r#".foo[data-x=")"], button"#, vec!["button"]),
        (r#".foo[data-x="["] button"#, vec![r#".foo[data-x="["] button"#]),
        (r#".foo[data-x="a, button"]"#, vec![]),
        (r#"[data-x="a, .b"]"#, vec![r#"[data-x="a, .b"]"#]),
        (r#"[data-x="\"], .b"]"#, vec![r#"[data-x="\"], .b"]"#]),
        (r".foo\(, button", vec!["button"]),
        (r"button\.primary", vec![r"button\.primary"]),
        (":is(.a, button)", vec![":is(.a, button)"]),
        (":where(.a, .b button)", vec![":where(.a, .b button)"]),
        (":not(.a)", vec![":not(.a)"]),
        ("button:has(.a)", vec!["button:has(.a)"]),
        ("button/* .a */, .b/**/.c", vec!["button"]),
        ("BUTTON", vec!["BUTTON"]),
    ] {
        assert_eq!(names(&format!("{list} {{ color: red }}")), found, "{list}");
    }
}

#[test]
fn finds_tailwinds_import_however_it_is_written() {
    for sheet in
        ["@import\"tailwindcss\";", "@IMPORT url(tailwindcss);", "@import\n'tailwindcss/theme' layer(theme);"]
    {
        assert!(imports_tailwind(sheet), "{sheet}");
    }
    for sheet in ["/* @import \"tailwindcss\"; */", ".a::before { content: '; @import \"tailwindcss\";' }"] {
        assert!(!imports_tailwind(sheet), "{sheet}");
    }
}

#[test]
fn judges_every_sheet_of_a_package_with_tailwind_and_no_other() {
    let root = std::env::temp_dir().join(format!("weft-css-layers-{}", std::process::id()));
    let sheets = [
        ("web/dashboard/app/globals.css", "@layer ui-sdk;\n@import\n  \"tailwindcss\";\n"),
        ("web/dashboard/src/chart.css", "svg {\n  color: red;\n}\n"),
        ("web/site/src/styles/site.css", "/*\n@import \"tailwindcss\";\n*/\na {\n  color: red;\n}\n"),
    ];
    for (file, sheet) in sheets {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, sheet).unwrap();
    }
    let found = violations(&root, &sheets.map(|(file, _)| file.to_owned()));
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("web/dashboard/src/chart.css:1: `svg` in no layer"), "{found:?}");
}
