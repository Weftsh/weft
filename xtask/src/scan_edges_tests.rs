use super::{BEFORE, Strings, at_the_edges, misled};

const BAD: &str = "mod one;\nmod two;";

/// One failure for each text in front, which it names.
fn each(says: &str) -> Vec<String> {
    BEFORE.iter().map(|before| format!("{says} after {before:?}")).collect()
}

#[test]
fn says_the_text_in_front_and_which_of_the_three_it_was() {
    assert_eq!(misled(BAD, Strings::Skipped, |_| false), each("not found"));
    let anywhere = misled(BAD, Strings::Skipped, |text| text.contains("mod two;"));
    let (strings, comments): (Vec<_>, Vec<_>) =
        anywhere.into_iter().partition(|wrong| wrong.starts_with("found in a string after \"const F"));
    assert_eq!(strings.len(), 2, "{strings:?}");
    let (block, line): (Vec<_>, Vec<_>) = comments.into_iter().partition(|wrong| wrong.contains("(/* */)"));
    assert_eq!(block, each("found in a comment (/* */)"));
    assert_eq!(line, each("found in a comment (//)"));
}

#[test]
fn a_check_that_reads_strings_is_asked_the_rest() {
    let anywhere = misled(BAD, Strings::Read("as a test"), |text| text.contains(BAD));
    assert_eq!(anywhere, each("found in a comment (/* */)"));
}

#[test]
#[should_panic(expected = "say why the check reads strings")]
fn a_check_that_reads_strings_says_why() {
    at_the_edges(BAD, Strings::Read(" "), |_| true);
}

#[test]
#[should_panic(expected = "not found after \"// it's \\\"\\n\"")]
fn a_misled_check_fails_its_test() {
    at_the_edges(BAD, Strings::Skipped, |_| false);
}
