//! Static check: a shell test under `tools/` that waits for a program to write a file waits a minute or more. The limit
//! only says "this hangs", and costs nothing while nothing hangs: with ten seconds `mcp-registry_test.sh` gave up on a
//! stand-in that a crowded Mac was still starting (#2353).
//!
//! It reads `for ... in $(seq ...)` (or `{1..100}`) with a `sleep` and a test of a file in the loop itself. It does not see
//! a `while`, a `for ((...))`, a test of the file in a function that the loop calls. What a Python test waits for is `tools_lib_python_waits.rs`'s.

use regex_lite::Regex;

/// How long a wait for a file goes on at the least, in seconds.
const AT_LEAST: f64 = 60.0;

/// The start of a loop that counts: what `seq` is given, or the two ends in braces.
const COUNTS: &str = r"(?:^|[\s;&|(){}])(for)\s+\w+\s+in\s+(?:\$\(\s*seq\s([^\n;]*)\)|`\s*seq\s([^\n;`]*)`|\{(\d+)\.\.(\d+)\})\s*[;\n]\s*do\s";

/// What asks whether a file is there.
const FILE_TESTS: [&str; 13] = ["-a", "-b", "-c", "-d", "-e", "-f", "-h", "-L", "-p", "-r", "-s", "-S", "-x"];

/// What leaves a loop.
const LEAVES: [&str; 3] = ["break", "return", "exit"];
/// What has it go round again.
const GOES_ON: [&str; 2] = ["sleep", "continue"];

/// What is wrong with the script `rel`, whose `text` has no comments: each short wait for a file, and each whose length
/// cannot be read.
pub(super) fn refused(rel: &str, text: &str) -> Vec<String> {
    if !rel.ends_with("_test.sh") {
        return Vec::new();
    }
    let counts = match Regex::new(COUNTS) {
        Ok(counts) => counts,
        Err(error) => return vec![format!("COUNTS is no pattern: {error}")],
    };
    let mut problems = Vec::new();
    for found in counts.captures_iter(text) {
        let (Some(head), Some(at)) = (found.get(0), found.get(1)) else { continue };
        let body = body(text.get(head.end()..).unwrap_or_default());
        let sleeps = sleeps(&body);
        if sleeps.is_empty() || !waits_for_a_file(&body) {
            continue;
        }
        let given = |group| found.get(group).map(|part| part.as_str());
        let times = match (given(2).or(given(3)), given(4), given(5)) {
            (Some(seq), _, _) => times(&seq.split_whitespace().collect::<Vec<_>>()),
            (None, Some(first), Some(last)) => times(&[first, last]),
            _ => None,
        };
        let line = text.get(..at.start()).unwrap_or_default().matches('\n').count() + 1;
        let seconds = times.zip(sleeps.into_iter().sum::<Option<f64>>()).map(|(times, each)| times * each);
        match seconds {
            // A tenth has no exact value in binary.
            Some(seconds) if seconds > AT_LEAST - 0.001 => {}
            Some(seconds) => problems.push(format!(
                "{rel}:{line}: gives up on a file after {seconds:.0} seconds, and a crowded machine may take longer to start \
                 what writes it (issue 2353): wait {AT_LEAST} seconds or more, which costs nothing when it comes sooner"
            )),
            None => problems.push(format!(
                "{rel}:{line}: how long this waits for a file cannot be read here: say how often and the seconds of its \
                 `sleep` in numbers, {AT_LEAST} seconds or more in all"
            )),
        }
    }
    problems
}

/// How many numbers `seq` prints: `<last>`, `<first> <last>` or `<first> <step> <last>`.
fn times(seq: &[&str]) -> Option<f64> {
    let numbers: Vec<f64> = seq.iter().map(|word| word.parse().ok()).collect::<Option<_>>()?;
    let (first, step, last) = match *numbers.as_slice() {
        [last] => (1.0, 1.0, last),
        [first, last] => (first, 1.0, last),
        [first, step, last] if step != 0.0 => (first, step, last),
        _ => return None,
    };
    Some((((last - first) / step + 1e-9).floor() + 1.0).max(0.0))
}

/// A word or an operator of a script.
#[derive(Clone, Copy)]
struct Token<'a> {
    text: &'a str,
    /// Whether a command begins here.
    begins: bool,
}

/// What stands between a loop's `do`, after which `text` begins, and its `done`, without the loops in it.
fn body(text: &str) -> Vec<Token<'_>> {
    let mut depth = 1;
    let mut body = Vec::new();
    let mut rest = text;
    let mut begins = true;
    while let Some(token) = next(&mut rest) {
        match token {
            "do" if begins => depth += 1,
            "done" if begins => depth -= 1,
            _ if depth == 1 => body.push(Token { text: token, begins }),
            _ => {}
        }
        if depth == 0 {
            break;
        }
        begins = matches!(
            token,
            "\n" | ";"
                | "&&"
                | "||"
                | "|"
                | "&"
                | "("
                | ")"
                | "`"
                | "{"
                | "!"
                | "do"
                | "if"
                | "then"
                | "elif"
                | "else"
        ) || (begins && token == "command");
    }
    body
}

/// Takes the next word or operator off `rest`. A word keeps its quotes and what is between them.
fn next<'a>(rest: &mut &'a str) -> Option<&'a str> {
    const OPERATORS: [&str; 9] = ["&&", "||", "\n", ";", "|", "&", "(", ")", "`"];
    *rest = rest.trim_start_matches([' ', '\t', '\r']);
    while let Some(next_line) = rest.strip_prefix("\\\n") {
        *rest = next_line.trim_start_matches([' ', '\t', '\r']);
    }
    let end = OPERATORS.iter().find(|operator| rest.starts_with(**operator)).map(|operator| operator.len());
    let end = end.unwrap_or_else(|| {
        let (mut quote, mut escaped) = (None, false);
        let ends = |(_, c): &(usize, char)| {
            if escaped {
                escaped = false;
            } else if *c == '\\' && quote != Some('\'') {
                escaped = true;
            } else if quote == Some(*c) {
                quote = None;
            } else if quote.is_none() && matches!(c, '"' | '\'') {
                quote = Some(*c);
            } else {
                return quote.is_none() && " \t\r\n;|&()`".contains(*c);
            }
            false
        };
        rest.char_indices().find(ends).map_or(rest.len(), |(at, _)| at)
    });
    let (token, after) = rest.split_at_checked(end)?;
    *rest = after;
    (!token.is_empty()).then_some(token)
}

/// The seconds of each `sleep` in a loop, or nothing for one that is not said in numbers.
fn sleeps(body: &[Token<'_>]) -> Vec<Option<f64>> {
    let after = |(at, token): (usize, &Token<'_>)| {
        (token.begins && token.text == "sleep").then(|| body.get(at + 1..).unwrap_or_default())
    };
    body.iter().enumerate().filter_map(after).map(seconds).collect()
}

/// What `sleep` makes of the words up to the end of its command.
fn seconds(words: &[Token<'_>]) -> Option<f64> {
    let words = words.iter().map(|word| word.text);
    let words =
        words.take_while(|word| !matches!(*word, "\n" | ";" | "&&" | "||" | "|" | "&" | ")" | "`" | "}"));
    words
        .map(|word| {
            let units = [("s", 1.0), ("m", 60.0), ("h", 3600.0), ("d", 86400.0)];
            let unit = units.iter().find_map(|(unit, long)| Some((word.strip_suffix(unit)?, *long)));
            let (number, long) = unit.unwrap_or((word, 1.0));
            number.parse::<f64>().ok().map(|number| number * long)
        })
        .sum()
}

/// Whether a loop ends, or no longer sleeps, once a file is there.
fn waits_for_a_file(body: &[Token<'_>]) -> bool {
    body.iter().enumerate().any(|(at, token)| {
        let closes = match token.text {
            "[" => "]",
            "[[" => "]]",
            "test" => "",
            _ => return false,
        };
        if !token.begins {
            return false;
        }
        let turned =
            at.checked_sub(1).and_then(|before| body.get(before)).is_some_and(|word| word.text == "!");
        let asks = body.get(at + 1..).unwrap_or_default();
        let (inside, asks) = match asks {
            [first, others @ ..] if first.text == "!" => (true, others),
            _ => (false, asks),
        };
        if !asks.first().is_some_and(|word| FILE_TESTS.contains(&word.text)) {
            return false;
        }
        let end = asks.iter().position(|word| {
            if closes.is_empty() {
                matches!(word.text, "\n" | ";" | "&&" | "||")
            } else {
                word.text == closes
            }
        });
        let Some(end) = end else { return false };
        let then = asks.get(end + usize::from(!closes.is_empty())..).unwrap_or_default();
        let is_there = turned == inside;
        match then {
            [and, then @ ..] if and.text == "&&" => waits(guarded(then, false).0, is_there),
            [or, then @ ..] if or.text == "||" => waits(guarded(then, false).0, !is_there),
            [_, word, then @ ..] if word.text == "then" => {
                let (first, other) = guarded(then, true);
                waits(first, is_there) || waits(guarded(other, true).0, !is_there)
            }
            _ => false,
        }
    })
}

/// Whether what runs when a file is there (or is not) makes the loop one that waits for it to come.
fn waits(guarded: &[Token<'_>], when_there: bool) -> bool {
    let ways: &[&str] = if when_there { &LEAVES } else { &GOES_ON };
    guarded.iter().any(|word| word.begins && ways.contains(&word.text))
}

/// What a test lets run: up to the end of its line or list, or with `branch` up to the `else` or `fi`; and what is after.
fn guarded<'a, 'b>(tokens: &'a [Token<'b>], branch: bool) -> (&'a [Token<'b>], &'a [Token<'b>]) {
    let mut depth = 0;
    let mut begun = false;
    let end = tokens.iter().position(|token| {
        let ends = if branch {
            matches!(token.text, "else" | "elif" | "fi")
        } else {
            matches!(token.text, ";" | "&") || (begun && token.text == "\n")
        };
        begun |= token.text != "\n";
        match token.text {
            _ if depth == 0 && ends => return true,
            "{" | "if" if token.begins => depth += 1,
            "}" | "fi" if token.begins => depth -= 1,
            _ => {}
        }
        false
    });
    let end = end.unwrap_or(tokens.len());
    (tokens.get(..end).unwrap_or_default(), tokens.get(end + 1..).unwrap_or_default())
}

#[cfg(test)]
#[path = "tools_lib_waits_tests.rs"]
mod tests;
