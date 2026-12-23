//! Which build arguments a Dockerfile takes (decision 0077): the ARGs it declares, before its first FROM (for
//! the FROM lines) and in any stage. buildah, like Docker, warns of every build argument the Dockerfile does not
//! declare ("one or more build args were not consumed: [SECRET_KEY, ...]"), which wrote the names of a project's
//! secret variables into its build log. So only the declared ones, and the proxy variables every build takes,
//! are handed to it.

use std::collections::BTreeSet;

/// Build arguments every Dockerfile takes without declaring them, which buildah does not warn of either.
const PREDEFINED: [&str; 8] = [
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "FTP_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "ftp_proxy",
    "no_proxy",
];

/// The build arguments of 'args' that the Dockerfile 'text' declares, or that every build takes.
pub(crate) fn declared_only(args: &[(String, String)], text: &str) -> Vec<(String, String)> {
    let declared = declared(text);
    args.iter()
        .filter(|(key, _)| declared.contains(key) || PREDEFINED.contains(&key.as_str()))
        .cloned()
        .collect()
}

/// The names of the ARGs 'text' declares, one an instruction (`ARG <name>[=<default>]`); not 'ONBUILD ARG', which is
/// for images built from this one.
pub(crate) fn declared(text: &str) -> BTreeSet<String> {
    let names = instructions(text).into_iter().filter_map(|instruction| {
        let mut words = instruction.split_whitespace();
        let name = words.next().filter(|word| word.eq_ignore_ascii_case("ARG")).and(words.next())?;
        name.split('=').next().filter(|name| !name.is_empty()).map(str::to_owned)
    });
    names.collect()
}

/// Each instruction of 'text' on one line. Read as Docker reads the file: parser directives first (the escape
/// character), comments and blank lines left out, continued lines joined, and a heredoc's body skipped.
pub(crate) fn instructions(text: &str) -> Vec<String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut escape = '\\';
    let mut started = false;
    let mut instructions = Vec::new();
    let mut lines = text.lines().peekable();
    let mut heredocs: Vec<String> = Vec::new();
    while let Some(raw) = lines.next() {
        let line = raw.trim();
        if let Some(end) = heredocs.first() {
            if line == end {
                heredocs.remove(0);
            }
            continue;
        }
        if !started && line.starts_with('#') {
            if let Some(value) = directive(line, "escape") {
                if value == BACKTICK || value == "\\" {
                    escape = value.chars().next().unwrap_or('\\');
                }
                continue;
            }
            if directive(line, "syntax").is_some() || directive(line, "check").is_some() {
                continue;
            }
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        started = true;
        // The instruction, with its continued lines joined; a comment inside a continuation is left out.
        let mut joined = String::new();
        let mut piece = raw.trim_end();
        loop {
            match continued(piece, escape) {
                Some(head) => {
                    joined.push_str(head);
                    joined.push(' ');
                }
                None => {
                    joined.push_str(piece);
                    break;
                }
            }
            loop {
                match lines.next() {
                    Some(next) if next.trim().is_empty() || next.trim_start().starts_with('#') => {}
                    Some(next) => {
                        piece = next.trim_end();
                        break;
                    }
                    None => {
                        piece = "";
                        break;
                    }
                }
            }
            if piece.is_empty() {
                break;
            }
        }
        let joined = joined.trim().to_owned();
        heredocs = heredoc_ends(&joined);
        instructions.push(joined);
    }
    instructions
}

const BACKTICK: &str = "\u{60}";

/// The value of parser directive 'name' on comment line 'line', if it is that directive.
fn directive<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let rest = line.strip_prefix('#')?.trim_start();
    let (key, value) = rest.split_once('=')?;
    key.trim().eq_ignore_ascii_case(name).then(|| value.trim())
}

/// 'piece' without its trailing escape, if it ends in one that is not itself escaped.
fn continued(piece: &str, escape: char) -> Option<&str> {
    let head = piece.strip_suffix(escape)?;
    let trailing = head.chars().rev().take_while(|c| *c == escape).count();
    (trailing % 2 == 0).then_some(head)
}

/// The words that end the heredocs this instruction opens (<<EOF, <<-EOF, <<"EOF").
fn heredoc_ends(line: &str) -> Vec<String> {
    let mut ends = Vec::new();
    let mut rest = line;
    while let Some((_, after)) = rest.split_once("<<") {
        rest = after;
        let word = rest.trim_start_matches('-').split_whitespace().next().unwrap_or_default();
        let word = word.trim_matches(|c| c == '"' || c == '\'');
        if !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            ends.push(word.to_owned());
        }
    }
    ends
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(text: &str) -> Vec<String> {
        declared(text).into_iter().collect()
    }

    #[test]
    fn reads_the_args_declared_before_from_and_in_every_stage() {
        let text = "ARG BASE=alpine\nFROM $BASE AS build\nARG GREETING\nRUN true\nFROM scratch\n  arg WHO=x\nARG GREETING\n";
        assert_eq!(names(text), ["BASE", "GREETING", "WHO"]);
    }

    #[test]
    fn leaves_out_comments_heredoc_bodies_and_onbuild() {
        let text = "FROM scratch\n# ARG COMMENTED\nRUN <<EOF\nARG IN_HEREDOC\nEOF\nRUN <<-\"END\"\nARG IN_DASH\nEND\nONBUILD ARG LATER\nRUN echo ARG IN_RUN\nARG REAL\n";
        assert_eq!(names(text), ["REAL"]);
    }

    #[test]
    fn joins_continued_lines_and_reads_the_escape_directive() {
        assert_eq!(
            names("FROM scratch\nARG \\\n  GREETING\nARG OTHER=a\\\\\nARG NEXT\n"),
            ["GREETING", "NEXT", "OTHER"]
        );
        assert_eq!(names("FROM scratch\nARG \\\n# comment\n  GREETING\n"), ["GREETING"]);
        assert_eq!(names("# escape=\u{60}\nFROM scratch\nARG \u{60}\n  GREETING\n"), ["GREETING"]);
    }

    #[test]
    fn takes_one_name_an_arg_instruction_and_keeps_case() {
        assert_eq!(names("FROM scratch\nARG GREETING SECRET_KEY\nARG Greeting\n"), ["GREETING", "Greeting"]);
    }

    #[test]
    fn passes_only_declared_arguments_and_the_proxy_variables() {
        let args: Vec<(String, String)> =
            ["GREETING", "SECRET_KEY", "DATABASE_URL", "HTTP_PROXY", "greeting"]
                .iter()
                .map(|k| ((*k).to_owned(), "v".to_owned()))
                .collect();
        let passed = declared_only(&args, "FROM scratch\nARG GREETING\n");
        let keys: Vec<&str> = passed.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["GREETING", "HTTP_PROXY"]);
    }
}
