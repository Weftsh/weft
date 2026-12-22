//! One line of a `.env` file, as `weft env pull` prints it and an encrypted export mails it. Two kinds of reader take
//! the file: dotenv libraries, and a shell (`set -a; . ./.env`), which runs what a value holds unless it is quoted. So
//! a value is quoted wherever a shell would read it as anything but itself. What each reader gets is in decision 0200.

/// `NAME=value`: bare where both kinds of reader take it as it stands, in double quotes where it holds nothing they
/// treat apart there, in single quotes where it does, and in double quotes with each of those escaped where it holds a
/// `$` or a single quote as well. A line end is written as it is, which both read.
pub fn dotenv_line(name: &str, value: &str) -> String {
    let special = |c: char| matches!(c, '"' | '\\' | '$' | '`');
    let bare = value.chars().all(|c| c.is_ascii_alphanumeric() || "_-./:@%+,=?".contains(c));
    if bare {
        return format!("{name}={value}");
    }
    if !value.contains(special) {
        return format!("{name}=\"{value}\"");
    }
    // Next.js and Vite put a variable's value in for a `$` in single quotes too, unless a backslash is before it. And
    // some libraries take a backslash before the closing quote for an escape of it.
    if !value.contains(['$', '\'']) && !value.ends_with('\\') {
        return format!("{name}='{value}'");
    }
    let mut line = format!("{name}=\"");
    for c in value.chars() {
        if special(c) {
            line.push('\\');
        }
        line.push(c);
    }
    line.push('"');
    line
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::process::{Command, Stdio};

    use proptest::prelude::*;

    use super::dotenv_line;

    #[test]
    fn quotes_only_what_needs_it() {
        for (value, line) in [
            ("postgres://u:p@db:5432/shop?sslmode=require", "V=postgres://u:p@db:5432/shop?sslmode=require"),
            ("postgres://h/db?a=1&b=2", "V=\"postgres://h/db?a=1&b=2\""),
            ("", "V="),
            ("hello world", "V=\"hello world\""),
            ("it's", "V=\"it's\""),
            ("two\nlines", "V=\"two\nlines\""),
            (r#"{"a": 1}"#, r#"V='{"a": 1}'"#),
            (r"C:\dir", r"V='C:\dir'"),
            ("`id`", "V='`id`'"),
            (r"C:\", r#"V="C:\\""#),
            ("it's `$x`", r#"V="it's \`\$x\`""#),
        ] {
            assert_eq!(dotenv_line("V", value), line);
        }
    }

    /// Next.js and Vite take a line's quotes off, whichever they are, and then put a variable's value in for each `$`
    /// with no backslash before it.
    #[test]
    fn leaves_no_dollar_sign_for_next_or_vite_to_put_a_variable_in_for() {
        for (value, line) in [
            ("$2b$10$abcDEF", r#"V="\$2b\$10\$abcDEF""#),
            ("pa$$word", r#"V="pa\$\$word""#),
            (r#"{"a": "$HOME"}"#, r#"V="{\"a\": \"\$HOME\"}""#),
        ] {
            assert_eq!(dotenv_line("V", value), line);
        }
    }

    /// What `sh` holds in `V0`, `V1`, ... after it has read their lines.
    fn sourced(values: &[String]) -> Vec<String> {
        let mut script: String =
            values.iter().enumerate().map(|(n, value)| dotenv_line(&format!("V{n}"), value) + "\n").collect();
        for n in 0..values.len() {
            script += &format!("printf '%s\\000' \"$V{n}\"\n");
        }
        let mut shell = Command::new("sh")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        shell.stdin.take().unwrap().write_all(script.as_bytes()).unwrap();
        let read = shell.wait_with_output().unwrap();
        assert!(read.stderr.is_empty(), "{}", String::from_utf8_lossy(&read.stderr));
        String::from_utf8(read.stdout).unwrap().split_terminator('\0').map(str::to_owned).collect()
    }

    #[test]
    fn a_shell_that_reads_a_line_runs_nothing_its_value_holds() {
        // Each would say so on the shell's errors, which `sourced` holds empty.
        let run = "echo ran >&2";
        let values = [
            format!("`{run}`"),
            format!("$({run})"),
            format!("x&{run}"),
            format!("x;{run}"),
            format!("x\n{run}\n"),
            format!("it's `{run}` \"$({run})\"\\"),
        ];
        assert_eq!(sourced(&values), values);
        assert_eq!(sourced(&["postgres://h/db?a=1&pool=5".to_owned()]), ["postgres://h/db?a=1&pool=5"]);
    }

    proptest! {
        // A shell for each case, many values to a shell: a hundred lines a case, and the cases few.
        #![proptest_config(ProptestConfig::with_cases(16))]
        #[test]
        fn a_shell_that_reads_the_lines_holds_each_value_as_it_was_set(
            values in prop::collection::vec("([ -~]|[`$\"'\\\\\n\r\t&;|<>()#~*!]|[^\\x00]){0,24}", 100)
        ) {
            for line in values.iter().map(|value| dotenv_line("V", value)) {
                prop_assert!(line.match_indices('$').all(|(at, _)| line[..at].ends_with('\\')), "{line:?}");
            }
            prop_assert_eq!(sourced(&values), values);
        }
    }
}
