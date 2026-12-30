use super::super::{CASES, RULES, stems};
use super::{Held, Node, read};

fn text(line: usize, text: &str) -> Node {
    Node { line, above: Vec::new(), beside: None, bytes: 0..0, held: Held::Text(text.to_owned()) }
}

fn list(line: usize, items: Vec<Node>) -> Node {
    Node { held: Held::List(items), ..text(line, "") }
}

/// `node` without the bytes it stands in, which one test looks at alone.
fn placeless(node: Node) -> Node {
    let held = match node.held {
        Held::Mapping(pairs) => {
            Held::Mapping(pairs.into_iter().map(|(key, value)| (placeless(key), placeless(value))).collect())
        }
        Held::List(items) => Held::List(items.into_iter().map(placeless).collect()),
        text => text,
    };
    Node { bytes: 0..0, held, ..node }
}

/// The items under `list` in `yaml`, each as its line, its text, the comments above it and the one beside it.
fn items(yaml: &str) -> Vec<(usize, String, Vec<String>, Option<String>)> {
    let read = read(yaml).unwrap();
    let Some(Held::List(items)) = read.at("list").map(|list| &list.held) else { panic!("no list in {yaml}") };
    let said = |item: &Node| {
        (item.line, item.text().unwrap_or("-").to_owned(), item.above.clone(), item.beside.clone())
    };
    items.iter().map(said).collect()
}

fn item(
    line: usize,
    text: &str,
    above: &[&str],
    beside: Option<&str>,
) -> (usize, String, Vec<String>, Option<String>) {
    let above = above.iter().map(|comment| (*comment).to_owned()).collect();
    (line, text.to_owned(), above, beside.map(str::to_owned))
}

#[test]
fn reads_mappings_lists_and_texts_with_their_lines() {
    let yaml = "one: 'it''s'\ntwo:\n  - \"a\\tb\"\n  - [c, { d: e }]\nthree:\nfour: |-\n\n  f\n   # g\n";
    let inner = Node { held: Held::Mapping(vec![(text(4, "d"), text(4, "e"))]), ..text(4, "") };
    let whole = Held::Mapping(vec![
        (text(1, "one"), text(1, "it's")),
        (text(2, "two"), list(3, vec![text(3, "a\tb"), list(4, vec![text(4, "c"), inner])])),
        (text(5, "three"), text(5, "")),
        (text(6, "four"), text(6, "\nf\n # g")),
    ]);
    assert_eq!(placeless(read(yaml).unwrap()), Node { held: whole, ..text(1, "") });
}

#[test]
fn says_where_each_text_is_written() {
    let yaml = "é: &a 'it''s' # A.\nlist:\n  - &b b c  # B.\n  - \"d\n    e\"\n  - | # F.\n\n    f\n\n  - *a\n  - [g , h]\n  \
                -\n  - >-\n    i";
    let read = read(yaml).unwrap();
    let written = |node: &Node| yaml[node.bytes.clone()].to_owned();
    assert_eq!(written(read.at("é").unwrap()), "'it''s'");
    let items = read.at("list").and_then(Node::items).unwrap();
    let all = items.iter().flat_map(|item| item.items().unwrap_or(std::slice::from_ref(item)));
    let all: Vec<_> = all.map(written).collect();
    assert_eq!(all, ["b c", "\"d\n    e\"", "| # F.\n\n    f", "*a", "g", "h", "", ">-\n    i"]);
}

/// The parser gives the comment above a first item before the list begins, and one behind a `|` after the whole text.
#[test]
fn a_comment_belongs_to_what_it_stands_above_or_beside() {
    let yaml = "# File.\nlist: # Of the list.\n  # One.\n\n  # More.\n  - a # A.\n  # Two.\n  - |  # B.\n    b # no\n  \
                - # Three.\n    c\n  # Last.\nother: d\n";
    let read = read(yaml).unwrap();
    let Held::Mapping(pairs) = &read.held else { panic!("no mapping") };
    let keys: Vec<_> = pairs.iter().map(|(key, _)| (key.above.clone(), key.beside.as_deref())).collect();
    let (file, last) = (vec![" File.".to_owned()], vec![" Last.".to_owned()]);
    assert_eq!(keys, [(file.clone(), Some(" Of the list.")), (last, None)]);
    assert_eq!(read.above, file);
    let all = [
        item(6, "a", &[" One.", " More."], Some(" A.")),
        item(8, "b # no\n", &[" Two."], Some(" B.")),
        item(11, "c", &[" Three."], None),
    ];
    assert_eq!(items(yaml), all);
}

#[test]
fn a_comment_where_something_longer_ends_is_not_of_what_comes_next() {
    let yaml = "list:\n  - 'a\n    b' # A.\n  - [c,\n     d, # D.\n     # None.\n    ] # C.\n  - e\n";
    assert_eq!(items(yaml), [item(2, "a b", &[], None), item(4, "-", &[], None), item(8, "e", &[], None)]);
    let yaml = "list: ['a', # A.\n  # B.\n  'b'] # C.\n";
    assert_eq!(items(yaml), [item(1, "a", &[], Some(" A.")), item(3, "b", &[" B."], Some(" C."))]);
}

#[test]
fn an_alias_is_what_its_anchor_stands_for() {
    let yaml =
        "first:\n  # There.\n  - &one a\n  - &two\n    b: c\nlist:\n  # Here.\n  - *one # Too.\n  - *two\n";
    assert_eq!(items(yaml), [item(3, "a", &[" Here."], Some(" Too.")), item(5, "-", &[], None)]);
    let read = read(yaml).unwrap();
    let Some(Held::List(items)) = read.at("list").map(|list| &list.held) else { panic!("no list") };
    assert_eq!(items[1].at("b").cloned().map(placeless), Some(text(5, "c")));
}

#[test]
fn what_is_not_read_is_an_error_with_its_line() {
    for (yaml, line, why) in [
        ("a: 1\nb: [1\nc: 2\n", "line 3: ", ""),
        ("a: 1\n---\nb: 2\n", "line 2: ", "second document"),
        ("a: 1\n---\n", "line 2: ", "second document"),
        ("a: 1\nb: *c\nd: &c 1\n", "line 2: ", "unknown anchor"),
        ("a: &a\n  - 1\n  - *a\n", "line 3: ", "its own anchor"),
        ("a: &a { b: 1 }\nc:\n  <<: *a\n", "line 3: ", "merge key"),
        ("# Nothing.\n", "line 1: ", "nothing in it"),
    ] {
        let said = read(yaml).unwrap_err().to_string();
        assert!(said.starts_with(line) && said.contains(why), "{yaml}: {said}");
    }
}

/// `cargo xtask check` reads every rule, and the cases of every Rust one, at every change too, so no change to one has to
/// start this test.
#[test]
fn reads_every_file_of_weft_s_own_pack() {
    // The cases of a rule are in `<id>-test.yml`. A rule's own id may end so too (`program-written-by-its-own-test`).
    for (folder, after_id) in [(RULES, ""), (CASES, "-test")] {
        let folder = crate::own_tree::whole().join(folder);
        let names = stems(&folder).unwrap();
        assert!(!names.is_empty());
        for name in names {
            let file = std::fs::read_to_string(folder.join(format!("{name}.yml"))).unwrap();
            let read = read(&file).unwrap_or_else(|error| panic!("{name}: {error}"));
            let id = name.strip_suffix(after_id);
            assert!(id.is_some(), "{name}: not named `<id>{after_id}.yml`");
            assert_eq!(read.at("id").and_then(Node::text), id);
        }
    }
}
