use super::{cases_written_another_way, check, comments_under_an_attribute, files_under_an_issue, refused};

/// `true` ends well and finds nothing, as an ast-grep would whose answers these looks no longer read.
#[test]
fn none_of_them_passes_on_an_ast_grep_that_finds_nothing() {
    for look in [files_under_an_issue, comments_under_an_attribute, cases_written_another_way] {
        look("true").unwrap_err();
    }
    let said = check("true").unwrap_err().to_string();
    assert!(said.contains("a file left out under an issue") && said.contains("mended.rs"), "{said}");
}

#[test]
fn what_is_to_be_refused_says_its_part_and_nothing_else() {
    let said = || Err("a line and a block".into());
    refused(said(), &["a line", "a block"], &["a word"]).unwrap();
    for wrong in [
        refused(Ok(()), &["a line"], &[]),
        refused(said(), &["a line", "a word"], &[]),
        refused(said(), &["a line"], &["a block"]),
    ] {
        wrong.unwrap_err();
    }
}
