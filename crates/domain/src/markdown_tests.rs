use proptest::prelude::*;

use super::*;

/// `line` cut into a table row's cells as GitHub does: at each `|` no backslash escapes. Whether a backslash escapes
/// only a `|` or whatever follows it differs between its versions (`any`), so a value must stay in its cell under both.
fn cells(line: &str, any: bool) -> Vec<String> {
    let mut cells = vec![String::new()];
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        let cell = cells.last_mut().unwrap();
        match c {
            '|' => cells.push(String::new()),
            '\\' if chars.peek() == Some(&'|') => cell.push(chars.next().unwrap()),
            '\\' if any && chars.peek().is_some() => cell.extend([c, chars.next().unwrap()]),
            c => cell.push(c),
        }
    }
    cells
}

/// What is left of `text` once its code spans are taken out: a run of backticks closed by the next run as long.
fn outside_code(text: &str) -> String {
    let (mut left, mut rest) = (String::new(), text);
    while let Some(at) = rest.find('`') {
        left.push_str(&rest[..at]);
        let fence = rest[at..].chars().take_while(|c| *c == '`').count();
        let after = &rest[at + fence..];
        let mut from = 0;
        let end = loop {
            let Some(next) = after[from..].find('`') else { break None };
            let run = after[from + next..].chars().take_while(|c| *c == '`').count();
            if run == fence {
                break Some(from + next + run);
            }
            from += next + run;
        };
        match end {
            Some(end) => rest = &after[end..],
            // Never closed, so read as text: what a value must not manage.
            None => {
                left.push_str(&rest[at..at + fence]);
                rest = after;
            }
        }
    }
    left + rest
}

/// Text made to break out: markup, fences, cells, escapes, line breaks and Weft's own marker.
fn hostile() -> impl Strategy<Value = String> {
    let part = prop_oneof![
        Just("[x](https://look-alike.example)".to_owned()),
        Just("![x](https://look-alike.example/a.png)".to_owned()),
        Just("<img src=x>".to_owned()),
        Just("<!-- weft:preview shop prj_1 -->".to_owned()),
        Just("@acme/admins".to_owned()),
        "[`|\\\\ \n\r\t<>!*_\\[\\]()@#a]{0,6}",
        any::<String>(),
    ];
    proptest::collection::vec(part, 0..6).prop_map(|parts| parts.concat())
}

proptest! {
    #[test]
    fn a_value_is_shown_and_never_read_as_markup(value in hostile()) {
        let failed = Markdown::default().says("Failed: ").code(&value);
        let table = Markdown::default().table(&[("Status", failed), ("b", Markdown::default())]).to_string();
        prop_assert!(!table.contains('\r'), "{table:?}");
        prop_assert!(!table.contains("<!--"), "{table:?}");
        let rows: Vec<&str> = table.lines().collect();
        prop_assert_eq!(&rows[..2], ["| Status | b |", "| --- | --- |"]);
        prop_assert_eq!(rows.len(), 3, "{:?}", table);
        let row = rows[2];
        for any in [false, true] {
            let cells = cells(row, any);
            prop_assert_eq!(cells.len(), 4, "{:?}", row);
            prop_assert_eq!(outside_code(&cells[1]), " Failed:  ", "{:?}", row);
        }
        prop_assert_eq!(outside_code(&Markdown::default().code(&value).to_string()), "");
    }

    #[test]
    fn an_address_is_a_link_only_when_nothing_in_it_is_markup(value in hostile()) {
        let shown = Markdown::default().address(&value).to_string();
        if outside_code(&shown).is_empty() {
            return Ok(());
        }
        prop_assert_eq!(&shown, &value);
        prop_assert!(!shown.contains(['[', ']', '(', ')', '<', '>', '!', '@', '|', '`', ' ']));
    }
}

#[test]
fn shows_a_value_as_it_is_where_it_can() {
    let code = |value: &str| Markdown::default().code(value).to_string();
    for (value, shown) in [
        ("npm run build exited 1", "`npm run build exited 1`"),
        ("`git diff` exited 0", "`` `git diff` exited 0 ``"),
        ("a | b", "`a | b`"),
        ("two\nlines\t of\r\nit", "`two lines of it`"),
        ("", "` `"),
        ("safe\u{202e}gnp.exe", "`safe gnp.exe`"),
    ] {
        assert_eq!(code(value), shown);
    }
    let long = code(&"x".repeat(5_000));
    assert_eq!(long.chars().count(), 503, "cut, and said to be cut");
    let url = "https://feature-login--shop.preview.test:8443/_weft/x.png";
    assert_eq!(Markdown::default().address(url).as_str(), url);
}

/// A table reads a `|` as the end of a cell even in a code span; a line of text shows the backslash that stops it.
#[test]
fn escapes_a_bar_in_a_tables_cell_and_nowhere_else() {
    let branch = || Markdown::default().code("a|b");
    assert_eq!(branch().as_str(), "`a|b`");
    let table =
        Markdown::default().table(&[("Branch", branch()), ("Says", Markdown::default().says("Ready"))]);
    assert_eq!(table.as_str(), "| Branch | Says |\n| --- | --- |\n| `a\\|b` | Ready |\n");
}

#[test]
fn two_projects_of_one_name_have_markers_of_their_own() {
    let shop = ProjectSlug::parse("shop").unwrap();
    let marker = |id: &str| CommentMarker::of(&shop, &ProjectId::parse(id).unwrap());
    assert_eq!(marker("prj_1").as_str(), "<!-- weft:preview shop prj_1 -->");
    assert_ne!(marker("prj_1"), marker("prj_2"));
    assert!(!marker("prj_1").as_str().contains(CommentMarker::by_name(&shop).as_str()));
}
