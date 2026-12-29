use super::*;
use crate::scan::{Strings, at_the_edges};

/// Each type of `text` and its fields, as `name: words of its type`.
fn read(text: &str) -> Vec<(String, Vec<String>)> {
    let said = |field: &Field| format!("{}: {}", field.name, field.words().collect::<Vec<_>>().join(" "));
    declared(text).iter().map(|(name, fields)| (name.clone(), fields.iter().map(said).collect())).collect()
}

fn fields_of(text: &str) -> Vec<String> {
    read(text).remove(0).1
}

#[test]
fn reads_every_field_whatever_its_visibility_and_layout() {
    let text = "pub(crate) struct Report<T: Fn(u8) -> bool>
where
    T: Clone,
{
    pub server: String,
    hidden: u32,
    pub(crate) upstreams: std::collections::BTreeMap<
        String,
        Vec<(String, u16)>,
    >,
    pub r#type: fn(u8) -> Kind,
    pub last: [Kind; 3]
}";
    assert_eq!(
        fields_of(text),
        [
            "server: String",
            "hidden: u32",
            "upstreams: std collections BTreeMap String Vec String u16",
            "type: fn u8 Kind",
            "last: Kind 3",
        ]
    );
    assert_eq!(fields_of("struct One { a: String, b: Kind }"), ["a: String", "b: Kind"]);
}

#[test]
fn a_comment_and_a_string_are_no_code() {
    let text = r##"
// pub struct Gone { a: String }
/* pub struct Gone { /* a: String, */ } */
const TEXT: &str = "pub struct Gone { a: \"String\" }";
const RAW: &str = r#"pub struct Gone { a: "String" }"#;
const QUOTE: (char, u8, char) = ('"', b'"', '\'');
pub struct Kept<'a> {
    /// Its words, a `String`, and more: a comma.
    #[schema(value_type = Option<String>, example = "a, b: }")] // Not a field: String,
    pub words: Cow<'a, str>, /* old: String, */
    pub next: u8,
}
"##;
    assert_eq!(read(text), [("Kept".to_owned(), vec!["words: Cow a str".into(), "next: u8".into()])]);
}

#[test]
fn a_tuple_struct_counts_when_it_derives_what_reads_it() {
    let derived =
        "#[derive(Debug, serde::Deserialize)]\n#[serde(transparent)]\npub struct Said(pub String, Kind);";
    assert_eq!(fields_of(derived), ["0: String", "1: Kind"]);
    let path = "#[derive(Deserialize)]\nstruct Said(std::string::String);";
    assert_eq!(fields_of(path), ["0: std string String"]);
    // `OneLine<N>`'s own `Deserialize` cuts, and a unit struct says nothing.
    assert_eq!(fields_of("#[derive(Debug, Clone)]\npub struct OneLine<const N: usize>(String);"), [""; 0]);
    assert_eq!(fields_of("#[derive(Deserialize)]\npub struct Nothing;"), [""; 0]);
    // The derive of the item before is not its own.
    let two = "#[derive(Deserialize)]\npub struct A { a: u8 }\npub struct B(String);";
    assert_eq!(read(two)[1], ("B".to_owned(), vec![]));
}

#[test]
fn an_enum_is_one_field_of_all_its_variants_say() {
    let text = "pub enum Unread {\n    #[serde(rename = \"of\")]\n    Of { why: String },\n    #[schema(as = Text)]\n    No(u8),\n}";
    assert_eq!(fields_of(text), [": why String u8"]);
}

/// `ServiceState` has `Removed`, which carries nothing, and `weft_domain::Removed` is a struct that holds a text.
#[test]
fn what_a_variant_is_called_is_no_type() {
    let text = "pub enum State {\n    Running { port: u16, on: Kept<u8, u16> },\n    Removed,\n    Restored(Vec<(A, B)>, C),\n    \
                #[serde(other)]\n    Unknown,\n    Named(Named),\n    Last\n}";
    assert_eq!(fields_of(text), [": port u16 on Kept u8 u16 Vec A B C Named"]);
}

#[test]
fn only_a_known_cut_counts_and_a_field_never_read_is_told_apart() {
    let field =
        |attribute: &str| declared(&format!("struct A {{ {attribute} a: String }}")).remove(0).1.remove(0);
    assert!(field("#[serde(default, deserialize_with = \"weft_domain::cut_to::<64, _, _>\")]").is_cut());
    assert!(field("#[serde(default)]\n#[serde(deserialize_with = \"said_places\")]").is_cut());
    for other in ["deserialize_with = \"one_or_many\"", "with = \"cut_to\"", "rename = \"cut_to\"", "default"]
    {
        assert!(!field(&format!("#[serde({other})]")).is_cut(), "{other}");
    }
    assert!(!field("#[serde(skip_deserializing)]").is_read() && !field("#[serde(skip)]").is_read());
    assert!(field("#[serde(skip_serializing_if = \"String::is_empty\")]").is_read());
}

#[test]
fn is_asked_the_hard_cases() {
    at_the_edges("struct Report {\n    server: String,\n}", Strings::Skipped, |text| {
        read(text).contains(&("Report".to_owned(), vec!["server: String".to_owned()]))
    });
}
