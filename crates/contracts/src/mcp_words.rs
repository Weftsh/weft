//! Words from a call, as they are put before a person: a tool's arguments are what a model wrote, and a model may have
//! read them in a log line somebody wrote for it.

/// A text longer than this is said how long it is before it is shown, so whoever reads it knows to read to its end.
const LONG: usize = 200;

/// More spaces in a row than this are counted, not drawn: they would push what follows out of sight.
const DRAWN_SPACES: usize = 3;

/// The whole of `text` in quotes, on one line, with whatever draws as nothing, or draws what follows it otherwise (a line
/// break, a change of direction, a space of no width), written out as its number. Nothing of it is left out: a person says
/// yes to all of it, and the part not shown is where someone would hide what they are not meant to read.
pub(crate) fn quoted(text: &str) -> String {
    let characters = text.chars().count();
    let mut shown = if characters > LONG { format!("({characters} characters) \"") } else { "\"".to_owned() };
    let mut spaces = 0;
    // A last character of no text ends a run of spaces at the end.
    for c in text.chars().map(Some).chain([None]) {
        if c == Some(' ') {
            spaces += 1;
            continue;
        }
        if spaces > DRAWN_SPACES {
            shown.push_str(&format!("\\{{{spaces} spaces}}"));
        } else {
            shown.extend(std::iter::repeat_n(' ', spaces));
        }
        spaces = 0;
        match c {
            Some(c @ ('"' | '\\')) => shown.extend(['\\', c]),
            Some(c) if c.is_ascii_graphic() || c.is_alphanumeric() => shown.push(c),
            Some(c) => shown.push_str(&format!("\\u{{{:x}}}", u32::from(c))),
            None => {}
        }
    }
    shown.push('"');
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
        assert_eq!(quoted(&"x".repeat(203)), format!("(203 characters) \"{}\"", "x".repeat(203)));
    }

    /// What is pushed out of sight, or left out, is what a person says yes to without having read it.
    #[test]
    fn a_long_word_is_shown_to_its_end_and_its_padding_is_counted() {
        let hidden = format!("psql -c 'select 1' {}; rm -rf /data", " ".repeat(3000));
        assert_eq!(quoted(&hidden), "(3033 characters) \"psql -c 'select 1'\\{3001 spaces}; rm -rf /data\"");
        assert_eq!(quoted("a   b "), "\"a   b \"");
        assert_eq!(quoted("a    "), "\"a\\{4 spaces}\"");
        // Text cannot say it is padding: a backslash of its own is written twice.
        assert_eq!(quoted("\\{4 spaces}"), "\"\\\\{4 spaces}\"");
    }
}
