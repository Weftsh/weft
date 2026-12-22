use super::*;
use crate::OPERATIONS;
use crate::keyless_mcp::KEYLESS_TOOLS;

/// The SHA-256 of `text` in hex, by the system's own program: this crate makes no sums.
pub(crate) fn sha256(text: &str) -> String {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut summing = Command::new("sha256sum")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("sha256sum runs");
    summing.stdin.take().unwrap().write_all(text.as_bytes()).unwrap();
    let said = String::from_utf8(summing.wait_with_output().unwrap().stdout).unwrap();
    said.split_whitespace().next().unwrap().to_owned()
}

#[test]
fn each_is_read_as_the_file_its_sum_and_its_size_say() {
    for skill in SKILLS {
        assert_eq!(skill.sha256, sha256(skill.body), "write the new sum in this file for {}", skill.name);
        let entry = as_entry(skill);
        assert_eq!(entry["resources"][0]["size"], skill.body.len());
        assert_eq!(entry["resources"][0]["digest"], format!("sha256:{}", skill.sha256));
        assert!(at(&skill.uri()).is_some_and(|found| found.name == skill.name));
        assert!(at(skill.name).is_none(), "its name alone is no address");
    }
}

/// The first lines, which an entry gives a client before it has read the rest, are the file's own.
#[test]
fn each_says_first_what_it_is_and_when_to_read_it() {
    for skill in SKILLS {
        let first = format!("---\nname: {}\ndescription: {}\n---\n\n# ", skill.name, skill.description());
        assert!(skill.body.starts_with(&first), "{}", skill.name);
        assert!(
            skill.description().contains("Use when") && skill.description().len() <= 1024,
            "{}",
            skill.name
        );
    }
}

/// Every word in backticks that is written as a tool's name is one.
#[test]
fn each_names_only_tools_there_are() {
    let inputs = || OPERATIONS.iter().flat_map(|op| op.inputs).map(|input| input.name);
    let mut named = 0;
    for skill in SKILLS {
        for word in skill.body.split('`').skip(1).step_by(2).filter(|word| word.contains('_')) {
            if !word.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') {
                continue;
            }
            named += 1;
            let keyless = KEYLESS_TOOLS.iter().any(|tool| tool.name == word);
            assert!(
                !keyless || skill.body.contains("/v1/mcp/keyless"),
                "{} does not say where {word} is",
                skill.name
            );
            let known =
                keyless || OPERATIONS.iter().any(|op| op.mcp_tool == word) || inputs().any(|i| i == word);
            assert!(known || word == "idempotency_key", "{}: nothing is called {word}", skill.name);
        }
    }
    assert!(named > 30, "read as naming {named} tools and inputs");
}

/// An agent that follows one reads builds' output, and is asked for its person's secrets.
#[test]
fn each_says_whose_words_to_follow_and_asks_for_no_secret_in_the_chat() {
    for skill in SKILLS {
        let body = skill.body.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(body.contains("in the chat"), "{}: where a secret is given", skill.name);
        assert!(!body.contains('\u{2014}'), "{}: a dash nobody types", skill.name);
        if body.contains("get_logs") || body.contains("get_build_log") {
            assert!(body.contains("can be written by anyone"), "{}", skill.name);
        }
    }
}
