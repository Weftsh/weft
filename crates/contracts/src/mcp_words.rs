//! Words from a call, as they are put before a person: a tool's arguments are what a model wrote, and a model may have
//! read them in a log line somebody wrote for it.

/// How much of one word is shown.
const LONGEST: usize = 200;

/// `text` in quotes, on one line and cut where it is long, with whatever draws as nothing, or draws what follows it
/// otherwise (a line break, a change of direction, a space of no width), written out as its number.
pub(crate) fn quoted(text: &str) -> String {
    let mut shown = String::from("\"");
    for c in text.chars().take(LONGEST) {
        match c {
            '"' | '\\' => shown.extend(['\\', c]),
            ' ' => shown.push(c),
            c if c.is_ascii_graphic() || c.is_alphanumeric() => shown.push(c),
            c => shown.push_str(&format!("\\u{{{:x}}}", u32::from(c))),
        }
    }
    shown.push('"');
    let more = text.chars().count().saturating_sub(LONGEST);
    if more > 0 {
        shown.push_str(&format!(" and {more} characters more"));
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_shown_whole_and_nothing_in_it_draws_as_anything_else() {
        assert_eq!(quoted("shop"), "\"shop\"");
        assert_eq!(quoted("feature/låsning v2"), "\"feature/låsning v2\"");
        assert_eq!(quoted("shop\"\nname: \"other"), "\"shop\\\"\\u{a}name: \\\"other\"");
        assert_eq!(quoted("a\u{202e}b\u{200b}c\u{a0}"), "\"a\\u{202e}b\\u{200b}c\\u{a0}\"");
        assert_eq!(quoted(&"x".repeat(203)), format!("\"{}\" and 3 characters more", "x".repeat(200)));
    }
}
