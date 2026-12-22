use super::{Palette, problems, styles};

const FACES: &str = r#"const fonts = [
  face("Newsreader", 400, serifRegular),
  face("Newsreader", 400, serifItalic, "italic"),
  face("Schibsted Grotesk", 400, sansRegular),
  face("Schibsted Grotesk", 500, sansMedium),
].join("");"#;

fn in_sheet(sheet: &str) -> Vec<(usize, String)> {
    let named = ":root { --clay: #c96442; --clay-ink: #a1462a; --serif: x; --sans: x; --mono: x; }";
    let moved = "<p style={`--i:${i}`}>";
    problems(sheet, &Palette::of([named, moved, sheet].into_iter(), FACES))
}

#[track_caller]
fn refuses(sheet: &str, line: usize, why: &str) {
    let found = in_sheet(sheet);
    assert!(found.iter().any(|(at, problem)| *at == line && problem.contains(why)), "{sheet}: {found:?}");
}

#[track_caller]
fn allows(sheet: &str) {
    assert_eq!(in_sheet(sheet), Vec::new(), "{sheet}");
}

#[test]
fn refuses_a_colour_written_where_it_is_used() {
    refuses("  .vj-grade[data-grade=\"A\"] {\n    color: #2f6b3a;\n  }", 2, "#2f6b3a is a colour of its own");
    refuses(".cta:hover {\n  background: #33312c;\n}", 2, "#33312c is a colour of its own");
    refuses(".status-available { border-color: #4f5534 }", 1, "#4f5534 is a colour of its own");
    refuses(
        "p { background: color-mix(in srgb, #8a3b22 8%, transparent); }",
        1,
        "#8a3b22 is a colour of its own",
    );
}

#[test]
fn allows_the_palette_itself_and_what_only_looks_like_a_colour() {
    allows(":root {\n  --clay: #c96442;\n}");
    allows("#dc-copy { margin-top: 20px; }\na[href=\"#fff\"] { color: var(--clay); }");
    allows(
        "a { background: url(\"data:image/svg+xml,%3Csvg stroke='%23c96442'/%3E\"); box-shadow: 0 1px 0 rgb(31 30 27 / 0.12); }",
    );
}

#[test]
fn refuses_a_name_no_style_gives() {
    refuses(".vj-editor {\n  background: var(--paper-2, #f7f5f0);\n}", 2, "no style names --paper-2");
    allows(".log p { animation-delay: calc(var(--i) * 8%); }");
}

#[test]
fn refuses_a_weight_no_file_holds() {
    refuses(".log .live {\n  color: var(--clay-ink);\n  font-weight: 600;\n}", 3, "weight 600");
    refuses(".stack-total { font: 600 36px/1.1 var(--sans); }", 1, "weight 600");
    refuses(".vj-grade { font: 500 40px/1 var(--serif); }", 1, "weight 500");
    allows(
        ".a { font: 500 15px/1.2 var(--sans); }\n.b { font: italic 400 23px/1.2 var(--serif); }\n.c { font: 14.5px/1.95 var(--mono); }\n.d { font-weight: 500 }\n.e { font: inherit; }",
    );
}

#[test]
fn reads_only_a_pages_styles_and_says_their_lines() {
    let page = "---\nconst a = \"#c96442\";\n---\n<p>#fff</p>\n<style>\n  p { color: #123456; }\n</style>\n<p>#fff</p>";
    assert_eq!(in_sheet(&styles("x.astro", page)).first().map(|(line, _)| *line), Some(6));
    assert_eq!(in_sheet(&styles("x.astro", page)).len(), 1);
}
