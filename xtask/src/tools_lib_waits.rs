//! Static check: a shell test under `tools/` that waits for something gives it a minute or more. The limit only says "this
//! hangs", and costs nothing while nothing hangs: with ten seconds `mcp-registry_test.sh` gave up on a stand-in that a
//! crowded Mac was still starting (#2353), and `warm_test.sh` on a run that a crowded machine had still to start (#2378).
//!
//! It reads a `for` that counts (`$(seq ...)`, `{1..100}`, `1 2 3`) and sleeps, and that a `break`, `return`, `exit` or
//! `continue 2` leaves early, or that no longer sleeps once a test of a file says so; and `flock -w`. A length that is not
//! written in numbers is refused too, and so is each `for ((...))` or `{1..100..2}` that waits.
//!
//! It does not see a `while`, a way out or a `sleep` in a function that the loop calls, a `sleep` in a loop inside the one
//! that counts, one that a command which is no test of a file lets run (`kill -0 "$pid" && sleep 1`), nor `timeout`. A
//! `flock` in quotes is only text where `echo`, `grep` or the like is given it (`tools_lib_quotes.rs`): that of `echo
//! 'flock -w 10 9' | sh` goes unseen. What a Python test waits for is `tools_lib_python_waits.rs`'s.

use regex_lite::Regex;

use super::quotes::{self, Script};

/// How long a wait goes on at the least, in seconds.
const AT_LEAST: f64 = 60.0;

/// The start of a loop: what it goes over, or nothing where it is a `for ((...))`. What follows `do` is left, as the next
/// loop may begin right there.
const LOOP: &str =
    r"(?:^|[\s;&|(){}])(for)(?:\s+\w+\s+in\s+([^\n;]+?)\s*[;\n]|\s*\(\([^\n]*?\)\)\s*;?)\s*do\b";

/// A `flock`, by its name or a path. What follows it is left.
const FLOCK: &str = r#"(?:^|[\s;&|(){}`"'/])(flock)["']?[ \t]"#;

/// What asks whether a file is there.
const FILE_TESTS: [&str; 13] = ["-a", "-b", "-c", "-d", "-e", "-f", "-h", "-L", "-p", "-r", "-s", "-S", "-x"];

/// What a word may have around it or in it and be the same to a shell.
const QUOTES: [char; 3] = ['"', '\'', '\\'];

/// What ends a word, and is one by itself.
const OPERATORS: [&str; 9] = ["&&", "||", "\n", ";", "|", "&", "(", ")", "`"];
/// What sends what a command says elsewhere, or gives it what to read. The longer ones come first.
const REDIRECTIONS: [&str; 12] = ["&>>", "&>", "<<<", "<<-", "<<", "<>", "<&", "<", ">>", ">|", ">&", ">"];

/// What is wrong with the script `rel`: each short wait, and each whose length cannot be read.
pub(super) fn refused(rel: &str, script: &Script) -> Vec<String> {
    if !rel.ends_with("_test.sh") {
        return Vec::new();
    }
    let (loops, flocks) = match (Regex::new(LOOP), Regex::new(FLOCK)) {
        (Ok(loops), Ok(flocks)) => (loops, flocks),
        (Err(error), _) | (_, Err(error)) => return vec![format!("LOOP or FLOCK is no pattern: {error}")],
    };
    let text = script.bare.as_str();
    let after = |found: &regex_lite::Captures<'_>| {
        let line = text.get(..found.get(1)?.start())?.matches('\n').count() + 1;
        Some((line, text.get(found.get(0)?.end()..)?))
    };
    let mut waits = Vec::new();
    for found in loops.captures_iter(text) {
        let Some((line, after)) = after(&found) else { continue };
        let times = match found.get(2).map(|over| times(over.as_str())) {
            Some(Times::NotCounted) => continue,
            Some(Times::Counted(times)) => Some(times),
            Some(Times::Unread) | None => None,
        };
        let after = quotes::words_of_loop(after);
        let body = body(&after);
        let sleeps = sleeps(&body);
        if !sleeps.is_empty() && (is_left(&body) || stops_sleeping(&body)) {
            waits.push((
                line,
                times.zip(sleeps.into_iter().sum::<Option<f64>>()).map(|(times, each)| times * each),
            ));
        }
    }
    for found in flocks.captures_iter(&script.code) {
        let Some((line, after)) = after(&found) else { continue };
        waits.extend(flock_limit(after).map(|seconds| (line, seconds)));
    }
    waits.sort_by_key(|(line, _)| *line);
    waits.into_iter().filter_map(|(line, seconds)| said(rel, line, seconds)).collect()
}

/// What is wrong with a wait of so many seconds, or of a length that cannot be read.
fn said(rel: &str, line: usize, seconds: Option<f64>) -> Option<String> {
    match seconds {
        // A tenth has no exact value in binary.
        Some(seconds) if seconds > AT_LEAST - 0.001 => None,
        Some(seconds) => Some(format!(
            "{rel}:{line}: gives up after {} seconds, and a crowded machine may take longer to do what it waits for (issue \
             2353): wait {AT_LEAST} seconds or more, which costs nothing when it comes sooner",
            (seconds * 1000.0).round() / 1000.0
        )),
        None => Some(format!(
            "{rel}:{line}: how long this waits cannot be read here: say it in numbers, {AT_LEAST} seconds or more in all, a \
             loop as `for _ in $(seq 600)` with a `sleep 0.1`"
        )),
    }
}

/// How often a loop goes round.
enum Times {
    /// It goes over what it was given, and does not count.
    NotCounted,
    Counted(f64),
    Unread,
}

/// How often a loop goes round that goes over `over`.
fn times(over: &str) -> Times {
    let words: Vec<String> = tokens(over)
        .filter(|word| !matches!(*word, "$" | "(" | ")" | "`" | "command"))
        .map(|word| word.replace(QUOTES, ""))
        .collect();
    let is_seq = |word: &String| word.rsplit('/').next() == Some("seq");
    let counted = match words.as_slice() {
        [] => return Times::NotCounted,
        [seq, given @ ..] if is_seq(seq) => {
            numbers(given.iter().map(String::as_str)).and_then(|n| printed(&n))
        }
        words if words.iter().any(is_seq) => None,
        [braces] if braces.starts_with('{') && braces.contains("..") => {
            numbers(braces.trim_matches(['{', '}']).split("..")).and_then(|ends| match *ends.as_slice() {
                [first, last] => Some((last - first).abs() + 1.0),
                // With a step a Mac's bash 3.2 goes round once.
                _ => None,
            })
        }
        words => match numbers(words.iter().map(String::as_str)) {
            Some(listed) => Some(listed.iter().map(|_| 1.0).sum()),
            None => return Times::NotCounted,
        },
    };
    counted.map_or(Times::Unread, Times::Counted)
}

/// Every one of `words` as a number, or nothing when one is none.
fn numbers<'a>(words: impl Iterator<Item = &'a str>) -> Option<Vec<f64>> {
    words.map(|word| word.parse().ok()).collect()
}

/// How many numbers `seq` prints: `<last>`, `<first> <last>` or `<first> <step> <last>`.
fn printed(seq: &[f64]) -> Option<f64> {
    let (first, step, last) = match *seq {
        [last] => (1.0, 1.0, last),
        [first, last] => (first, 1.0, last),
        [first, step, last] if step != 0.0 => (first, step, last),
        _ => return None,
    };
    Some((((last - first) / step + 1e-9).floor() + 1.0).max(0.0))
}

/// How long the `flock` waits whose words `after` begins with: nothing when it says no limit, and `Some(None)` when its
/// limit cannot be read.
fn flock_limit(after: &str) -> Option<Option<f64>> {
    let mut words =
        tokens(after).take_while(|word| !OPERATORS.contains(word)).map(|word| word.replace(QUOTES, ""));
    // Its own options end at the file it locks: what comes after that is the command it runs.
    while let Some(option) = words.next().filter(|word| word.starts_with('-')) {
        let (name, given) =
            option.split_once('=').map_or((option.as_str(), None), |(name, given)| (name, Some(given)));
        let limit = if let Some(long) = name.strip_prefix("--") {
            // `flock` takes the start of a long name too.
            if !long.is_empty() && "conflict-exit-code".starts_with(long) && given.is_none() {
                words.next();
            }
            let is_limit = !long.is_empty() && ["timeout", "wait"].iter().any(|name| name.starts_with(long));
            is_limit.then(|| given.map(str::to_owned))
        } else {
            // Of letters in one word, the first that takes something takes the rest.
            match option.find(['w', 'E']).and_then(|at| option.split_at_checked(at + 1)) {
                Some((letters, given)) if letters.ends_with('w') => {
                    Some((!given.is_empty()).then(|| given.to_owned()))
                }
                Some((_, "")) => {
                    words.next();
                    None
                }
                _ => None,
            }
        };
        if let Some(given) = limit {
            return Some(given.or_else(|| words.next()).and_then(|seconds| seconds.parse().ok()));
        }
    }
    None
}

/// A word or an operator of a loop.
#[derive(Clone, Copy)]
struct Token<'a> {
    text: &'a str,
    /// Whether a command begins here.
    begins: bool,
    /// In how many loops inside this one it stands.
    loops: usize,
}

impl Token<'_> {
    /// Whether this runs `name`, by its name or a path, with or without quotes.
    fn runs(&self, name: &str) -> bool {
        self.begins && self.text.replace(QUOTES, "").rsplit('/').next() == Some(name)
    }
}

/// What stands between a loop's `do`, after which `text` begins, and its `done`.
fn body(text: &str) -> Vec<Token<'_>> {
    const BEFORE_A_COMMAND: [&str; 7] = ["{", "!", "do", "if", "then", "elif", "else"];
    let mut loops = 0;
    let mut body = Vec::new();
    let mut begins = true;
    for text in tokens(text) {
        match text {
            "done" if begins && loops == 0 => break,
            "done" if begins => loops -= 1,
            _ => body.push(Token { text, begins, loops }),
        }
        loops += usize::from(begins && text == "do");
        let sets = |(name, _): (&str, &str)| name.chars().all(|c| c.is_alphanumeric() || c == '_');
        begins = OPERATORS.contains(&text)
            || BEFORE_A_COMMAND.contains(&text)
            || (begins
                && (matches!(text, "command" | "builtin" | "env") || text.split_once('=').is_some_and(sets)));
    }
    body
}

/// The words and operators of `text`, without what is sent elsewhere (`2>/dev/null`). A word keeps its quotes and what is
/// between them.
fn tokens(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        loop {
            rest = rest.trim_start_matches([' ', '\t', '\r']);
            let of_a_number = rest.trim_start_matches(|c: char| c.is_ascii_digit());
            if let Some(next_line) = rest.strip_prefix("\\\n") {
                rest = next_line;
            } else if let Some(to) = REDIRECTIONS.iter().find_map(|sent| of_a_number.strip_prefix(sent)) {
                let to = to.trim_start_matches([' ', '\t']);
                rest = to.get(word_end(to)..)?;
            } else {
                break;
            }
        }
        let operator = OPERATORS.iter().find(|operator| rest.starts_with(**operator));
        let (token, after) =
            rest.split_at_checked(operator.map_or_else(|| word_end(rest), |found| found.len()))?;
        rest = after;
        (!token.is_empty()).then_some(token)
    })
}

/// Where the word ends that `text` begins with.
fn word_end(text: &str) -> usize {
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
            return quote.is_none() && " \t\r\n;|&()`<>".contains(*c);
        }
        false
    };
    text.char_indices().find(ends).map_or(text.len(), |(at, _)| at)
}

/// The seconds of each `sleep` in a loop itself, or nothing for one that is not said in numbers.
fn sleeps(body: &[Token<'_>]) -> Vec<Option<f64>> {
    let after = |(at, token): (usize, &Token<'_>)| {
        (token.loops == 0 && token.runs("sleep")).then(|| body.get(at + 1..).unwrap_or_default())
    };
    body.iter().enumerate().filter_map(after).map(seconds).collect()
}

/// What `sleep` makes of the words up to the end of its command.
fn seconds(words: &[Token<'_>]) -> Option<f64> {
    let words = words.iter().map(|word| word.text).take_while(|word| !OPERATORS.contains(word));
    words
        .map(|word| {
            let word = word.replace(QUOTES, "");
            let units = [("s", 1.0), ("m", 60.0), ("h", 3600.0), ("d", 86400.0)];
            let unit = units.iter().find_map(|(unit, long)| Some((word.strip_suffix(unit)?, *long)));
            let (number, long) = unit.unwrap_or((&word, 1.0));
            number.parse::<f64>().ok().map(|number| number * long)
        })
        .sum()
}

/// Whether something in a loop ends it before its count does. In parentheses it would only end those.
fn is_left(body: &[Token<'_>]) -> bool {
    let mut parentheses = 0_usize;
    body.iter().enumerate().any(|(at, token)| {
        match token.text {
            "(" => parentheses += 1,
            // One alone ends a pattern of a `case`.
            ")" => parentheses = parentheses.saturating_sub(1),
            _ => {}
        }
        // The loops it says to leave, one when it says none.
        let next = body.get(at + 1).map_or("\n", |next| next.text);
        let many = if OPERATORS.contains(&next) { 1 } else { next.parse().unwrap_or(usize::MAX) };
        let leaves = ["return", "exit"].iter().any(|name| token.runs(name))
            || (token.runs("break") && many > token.loops)
            || (token.runs("continue") && many > token.loops + 1);
        leaves && parentheses == 0
    })
}

/// Whether a test of a file says whether a loop still sleeps.
fn stops_sleeping(body: &[Token<'_>]) -> bool {
    body.iter().enumerate().any(|(at, token)| {
        let mut asks = body
            .get(at + 1..)
            .unwrap_or_default()
            .iter()
            .map(|word| word.text)
            .skip_while(|word| *word == "!");
        let is_test = token.begins && matches!(token.text, "[" | "[[" | "test");
        is_test
            && asks.next().is_some_and(|word| FILE_TESTS.contains(&word))
            && lets_sleep(body.get(at + 1..).unwrap_or_default())
    })
}

/// Whether what a test lets run sleeps, or goes on to the next round: up to the end of its list, or of the `if` it is for.
fn lets_sleep(after: &[Token<'_>]) -> bool {
    let mut depth = 0;
    let mut before = "";
    for (at, token) in after.iter().enumerate() {
        match token.text {
            "{" | "if" if token.begins => depth += 1,
            "}" | "fi" if token.begins => depth -= 1,
            ";" | "\n" | "&" if depth == 0 && !matches!(before, "&&" | "||" | "\n") => {
                let next = after.iter().skip(at + 1).find(|next| next.text != "\n");
                if next.is_none_or(|next| next.text != "then") {
                    return false;
                }
                depth += 1;
            }
            _ if depth < 0 => return false,
            _ if token.loops == 0 && (token.runs("sleep") || token.runs("continue")) => return true,
            _ => {}
        }
        before = token.text;
    }
    false
}

#[cfg(test)]
#[path = "tools_lib_waits_tests.rs"]
mod tests;
