//! Shared readers of fenced `sh`/`bash` in `docs/e2e/*.md`.
//! Both `e2e_env` and `e2e_hosts` ask these so a fix to one fence reader cannot leave the other wrong.

use std::path::{Path, PathBuf};

pub(crate) const FLOWS: &str = "docs/e2e";

/// Words that introduce a command in shell grammar (`do host …`, `then host …`, `time host …`).
const COMMAND_INTROS: &[&str] = &["do", "then", "else", "elif", "if", "while", "until", "time"];

/// Markdown files under `docs/e2e/`, sorted.
pub(crate) fn flow_files(root: &Path) -> std::io::Result<Vec<PathBuf>> {
    let dir = root.join(FLOWS);
    let mut out = Vec::new();
    for entry in std::fs::read_dir(&dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "md") {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}

/// 1-based line numbers and the code of each line inside a fenced `sh` or `bash` block.
pub(crate) fn shell_lines(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut in_shell = false;
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        let trimmed = line.trim();
        if !in_shell {
            if trimmed == "```sh" || trimmed == "```bash" {
                in_shell = true;
            }
            continue;
        }
        if trimmed == "```" {
            in_shell = false;
            continue;
        }
        out.push((number, line));
    }
    out
}

/// Code before a `#` that starts a shell comment word, and the comment after it (without the `#`).
pub(crate) fn split_comment(line: &str) -> (&str, &str) {
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut quote: Option<u8> = None;
    while let Some(&c) = bytes.get(i) {
        // A backslash quotes the next character, except inside single quotes.
        if c == b'\\' && quote != Some(b'\'') {
            i += 2;
            continue;
        }
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if c == b'\'' || c == b'"' {
            quote = Some(c);
            i += 1;
            continue;
        }
        if c == b'#' && comment_starts_here(bytes, i) {
            return (&line[..i], &line[i + 1..]);
        }
        i += 1;
    }
    (line, "")
}

/// In a shell, `#` starts a comment only when it begins a word.
pub(crate) fn comment_starts_here(bytes: &[u8], i: usize) -> bool {
    i == 0 || matches!(bytes.get(i.wrapping_sub(1)).copied(), Some(b' ' | b'\t' | b';' | b'&' | b'|' | b'('))
}

/// Whether index `i` can start a shell command: line start, after `;|&(\n{`, after `!`, or after
/// `do` / `then` / `else` / `elif` / `time`.
pub(crate) fn at_command(code: &str, i: usize) -> bool {
    let bytes = code.as_bytes();
    if i >= bytes.len() || !code.is_char_boundary(i) {
        return false;
    }
    if i == 0 {
        return true;
    }
    let mut j = i;
    while j > 0 && matches!(bytes.get(j - 1).copied(), Some(b' ' | b'\t')) {
        j -= 1;
    }
    if j == 0 {
        return true;
    }
    let Some(prev) = bytes.get(j - 1).copied() else {
        return true;
    };
    if matches!(prev, b';' | b'|' | b'&' | b'(' | b'\n' | b'{') {
        return true;
    }
    if prev == b'!' {
        return j == 1
            || matches!(
                bytes.get(j - 2).copied(),
                Some(b' ' | b'\t' | b';' | b'|' | b'&' | b'(' | b'\n' | b'{') | None
            );
    }
    let before = &code[..j];
    for word in COMMAND_INTROS {
        if let Some(rest) = before.strip_suffix(word)
            && (rest.is_empty()
                || rest.as_bytes().last().is_some_and(|c| {
                    c.is_ascii_whitespace() || matches!(c, b';' | b'|' | b'&' | b'(' | b'\n' | b'{')
                }))
        {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{at_command, split_comment};

    #[test]
    fn split_comment_keeps_hash_inside_quotes_and_dollar_hash() {
        assert_eq!(split_comment(r#"echo "a # b" # end"#), (r#"echo "a # b" "#, " end"));
        assert_eq!(split_comment("echo $# ; true"), ("echo $# ; true", ""));
        assert_eq!(split_comment("echo a#b"), ("echo a#b", ""));
    }

    #[test]
    fn split_comment_backslash_outside_single_quotes() {
        // `\'` outside single quotes escapes the quote; `#` after is still code until a real comment.
        let (code, comment) = split_comment(r"printf '\'   # only here");
        assert!(code.contains(r"\'"), "{code}");
        assert_eq!(comment.trim_start(), "only here");
    }

    #[test]
    fn at_command_after_do_then_else_brace_bang_and_time() {
        for (line, at) in [
            ("do host x", 3usize),
            ("then host x", 5),
            ("else host x", 5),
            ("{ host x; }", 2),
            ("! host x", 2),
            ("time host x", 5),
            ("for h in a; do host $h; done", "for h in a; do ".len()),
            ("if true; then host x; fi", "if true; then ".len()),
            ("if host x; then true; fi", "if ".len()),
            ("while host x; do true; done", "while ".len()),
            ("until host x; do true; done", "until ".len()),
        ] {
            assert!(at_command(line, at), "{line} at {at}");
        }
    }
}
