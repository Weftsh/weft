//! The structs and enums a file of Rust declares and what serde reads each of their fields from, read as Rust's own
//! words and marks: a field counts whatever its visibility and however its line is laid out, and what a comment or a
//! string says is no code.

/// Deserialisers that hold what they read to a length: each cuts text as `weft_domain::OneLine<N>` does. A field read
/// by any other (`one_or_many`, say) is text of any length still.
const CUTS: [&str; 2] = ["cut_to", "said_places"];

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Word(String),
    /// What a string or a character's quotes hold.
    Text(String),
    Mark(char),
}

/// One field of a struct, by its name or its place, or an enum's variants under no name.
pub(in crate::security) struct Field {
    pub(super) name: String,
    attributes: Vec<Token>,
    of: Vec<Token>,
    /// For an enum's variants, whether one of them takes any word (`#[serde(other)]`).
    takes_any_word: bool,
}

impl Field {
    /// Whether it is an enum's variants, and a word that is none of them refuses the message it is in.
    pub(in crate::security) fn refuses_a_new_word(&self) -> bool {
        self.name.is_empty() && !self.takes_any_word
    }

    /// Each word of its type, and of the types inside it.
    pub(in crate::security) fn words(&self) -> impl Iterator<Item = &str> {
        self.of.iter().filter_map(|token| match token {
            Token::Word(word) => Some(word.as_str()),
            _ => None,
        })
    }

    /// Whether it is read from the wire at all.
    pub(in crate::security) fn is_read(&self) -> bool {
        !self.attributes.iter().any(|token| is(token, "skip") || is(token, "skip_deserializing"))
    }

    /// Whether what it holds is cut as it is read.
    pub(super) fn is_cut(&self) -> bool {
        self.attributes.windows(3).any(|said| match said {
            [with, Token::Mark('='), Token::Text(path)] if is(with, "deserialize_with") => {
                let function = path.split("::<").next().and_then(|path| path.rsplit("::").next());
                function.is_some_and(|function| CUTS.contains(&function))
            }
            _ => false,
        })
    }
}

fn is(token: &Token, word: &str) -> bool {
    matches!(token, Token::Word(said) if said == word)
}

/// Each struct and enum `text` declares, with its fields. A tuple struct is left out unless it derives its
/// `Deserialize`: one written by hand (`OneLine<N>`'s) holds what it reads in its own way.
pub(in crate::security) fn declared(text: &str) -> Vec<(String, Vec<Field>)> {
    let tokens = tokens(text);
    let mut found = Vec::new();
    let mut attributes = Vec::new();
    let mut at = 0;
    while let Some(token) = tokens.get(at) {
        let next = tokens.get(at + 1);
        match token {
            Token::Mark('#') if next == Some(&Token::Mark('[')) => {
                let end = closing(&tokens, at + 1);
                attributes.extend_from_slice(tokens.get(at + 2..end).unwrap_or_default());
                at = end;
            }
            Token::Word(word) if word == "pub" => {
                if next == Some(&Token::Mark('(')) {
                    at = closing(&tokens, at + 1);
                }
            }
            Token::Word(word) if word == "struct" || word == "enum" => {
                let open = body(&tokens, at + 2);
                let end = closing(&tokens, open);
                let inside = tokens.get(open + 1..end).unwrap_or_default();
                let fields = match tokens.get(open) {
                    Some(Token::Mark('{')) if word == "enum" => vec![variants(inside)],
                    Some(Token::Mark('{')) => fields(inside),
                    Some(Token::Mark('(')) if attributes.iter().any(|a| is(a, "Deserialize")) => {
                        fields(inside)
                    }
                    _ => Vec::new(),
                };
                if let Some(Token::Word(name)) = next {
                    found.push((name.clone(), fields));
                }
                attributes.clear();
                at = end;
            }
            _ => attributes.clear(),
        }
        at += 1;
    }
    found
}

/// Where the body of the item named just before `from` opens, past its generics: its `{` or `(`, or the `;` of one
/// with none.
fn body(tokens: &[Token], from: usize) -> usize {
    let mut depth = 0_usize;
    let mut before = None;
    for (at, token) in tokens.iter().enumerate().skip(from) {
        match token {
            Token::Mark('<') => depth += 1,
            Token::Mark('>') if before != Some(&Token::Mark('-')) => depth = depth.saturating_sub(1),
            Token::Mark('{' | '(' | ';') if depth == 0 => return at,
            _ => {}
        }
        before = Some(token);
    }
    tokens.len()
}

/// Where the bracket at `open` closes; the end of `tokens` for one that never does, and `open` for no bracket.
fn closing(tokens: &[Token], open: usize) -> usize {
    let mut depth = 0_usize;
    for (at, token) in tokens.iter().enumerate().skip(open) {
        match token {
            Token::Mark('(' | '[' | '{') => depth += 1,
            Token::Mark(')' | ']' | '}') => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 {
            return at;
        }
    }
    tokens.len()
}

/// The fields between a struct's braces, or its brackets, each up to the comma outside every bracket of its type.
fn fields(inside: &[Token]) -> Vec<Field> {
    let mut fields = Vec::new();
    let mut at = 0;
    while at < inside.len() {
        let mut attributes = Vec::new();
        while inside.get(at) == Some(&Token::Mark('#')) {
            let end = closing(inside, at + 1);
            attributes.extend_from_slice(inside.get(at + 2..end).unwrap_or_default());
            at = end + 1;
        }
        if inside.get(at).is_some_and(|token| is(token, "pub")) {
            let bracketed = inside.get(at + 1) == Some(&Token::Mark('('));
            at = if bracketed { closing(inside, at + 1) + 1 } else { at + 1 };
        }
        let name = match (inside.get(at), inside.get(at + 1), inside.get(at + 2)) {
            // One colon, and not a path's two: a tuple struct's field has a type alone.
            (Some(Token::Word(name)), Some(Token::Mark(':')), after) if after != Some(&Token::Mark(':')) => {
                at += 2;
                name.clone()
            }
            _ => fields.len().to_string(),
        };
        let mut of = Vec::new();
        let mut depth = 0_usize;
        while let Some(token) = inside.get(at) {
            match token {
                Token::Mark(',') if depth == 0 => break,
                Token::Mark('(' | '[' | '{' | '<') => depth += 1,
                Token::Mark('>') if of.last() == Some(&Token::Mark('-')) => {}
                Token::Mark(')' | ']' | '}' | '>') => depth = depth.saturating_sub(1),
                _ => {}
            }
            of.push(token.clone());
            at += 1;
        }
        at += 1;
        fields.push(Field { name, attributes, of, takes_any_word: false });
    }
    fields
}

/// An enum's variants as one field with no name: whatever text one of them carries, the enum is held whole.
fn variants(inside: &[Token]) -> Field {
    let mut of = Vec::new();
    let mut takes_any_word = false;
    let mut at = 0;
    while let Some(token) = inside.get(at) {
        if *token == Token::Mark('#') {
            let end = closing(inside, at + 1);
            let said = inside.get(at + 2..end).unwrap_or_default();
            takes_any_word |= said.iter().any(|token| is(token, "other"));
            at = end;
        } else {
            of.push(token.clone());
        }
        at += 1;
    }
    Field { name: String::new(), attributes: Vec::new(), of, takes_any_word }
}

fn tokens(text: &str) -> Vec<Token> {
    let part_of_a_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut tokens = Vec::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if rest.starts_with("//") {
            rest = rest.split_once('\n').map_or("", |(_, after)| after);
        } else if let Some(inside) = rest.strip_prefix("/*") {
            rest = past_comment(inside);
        } else if let Some((said, after)) = quoted(rest) {
            tokens.push(Token::Text(said.to_owned()));
            rest = after;
        } else if part_of_a_word(c) {
            let rest_of_it = rest.strip_prefix("r#").unwrap_or(rest);
            let end = rest_of_it.find(|c| !part_of_a_word(c)).unwrap_or(rest_of_it.len());
            let (word, after) = rest_of_it.split_at(end);
            tokens.push(Token::Word(word.to_owned()));
            rest = after;
        } else {
            if !c.is_whitespace() {
                tokens.push(Token::Mark(c));
            }
            rest = rest.get(c.len_utf8()..).unwrap_or_default();
        }
    }
    tokens
}

/// What follows a block comment, and those inside it, from just after it opens.
fn past_comment(mut rest: &str) -> &str {
    let mut depth = 1_usize;
    while depth > 0 {
        let close = rest.find("*/").unwrap_or(rest.len());
        match rest.find("/*").filter(|open| *open < close) {
            Some(open) => {
                depth += 1;
                rest = rest.get(open + 2..).unwrap_or_default();
            }
            None => {
                depth -= 1;
                rest = rest.get(close + 2..).unwrap_or_default();
            }
        }
        if rest.is_empty() {
            break;
        }
    }
    rest
}

/// The string or character `rest` starts with, plain, of bytes or raw, and what follows it. A lifetime is neither.
fn quoted(rest: &str) -> Option<(&str, &str)> {
    let plain = rest.strip_prefix(['b', 'c']).unwrap_or(rest);
    if let Some(raw) = plain.strip_prefix('r') {
        let inside = raw.trim_start_matches('#');
        let hashes = raw.len() - inside.len();
        return inside.strip_prefix('"')?.split_once(&format!("\"{}", "#".repeat(hashes)));
    }
    let quote = plain.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let inside = plain.strip_prefix(quote)?;
    let mut escaped = false;
    for (at, c) in inside.char_indices() {
        if c == quote && !escaped {
            return Some((inside.get(..at)?, inside.get(at + 1..)?));
        }
        escaped = c == '\\' && !escaped;
        // A character's quote closes after the one character, or what follows a backslash: else it is a lifetime's.
        if quote == '\'' && at > 0 && !inside.starts_with('\\') {
            return None;
        }
    }
    None
}

#[cfg(test)]
#[path = "agent_types_tests.rs"]
mod tests;
