//! The layouts every check that reads a call or an object in TypeScript or JavaScript is asked by its own tests, through
//! `in_every_layout`: a check that knows only the one its author looked at takes every other for nothing there (#1864).
//! `scan_edges.rs` is the same for Rust.

/// An object inside the one a check reads.
const NESTED: &str = "env: { X: \"1\" }";

/// Holds that a check does not pass over `read`, the text it reads in `piece`, in any layout that may stand in:
/// `"vps-size"` in `answersOf<T>("vps-size", "m")`. `seen` says whether the check found that text or said that it cannot
/// read it. `passed_over` names the layouts that it means to pass over, each with why.
pub(crate) fn in_every_layout(
    piece: &str,
    read: &str,
    passed_over: &[(&str, &str)],
    seen: impl Fn(&str) -> bool,
) {
    let wrong = misled_by_layouts(piece, read, passed_over, seen);
    assert!(wrong.is_empty(), "the check is misled about {read} in\n{piece}\n  - {}", wrong.join("\n  - "));
}

/// Each layout that misleads the check, with the text it was asked with, and each of `passed_over` that is not right.
pub(crate) fn misled_by_layouts(
    piece: &str,
    read: &str,
    passed_over: &[(&str, &str)],
    seen: impl Fn(&str) -> bool,
) -> Vec<String> {
    if !seen(piece) {
        return vec![format!("the piece as it is, in no other layout: not seen in {piece:?}")];
    }
    let asked = layouts(piece, read);
    let mut wrong = Vec::new();
    for (layout, text) in &asked {
        let meant = passed_over.iter().any(|(name, _)| name == layout);
        match (meant, seen(text)) {
            (false, false) => {
                wrong.push(format!("{layout}: neither found nor said to be unread in {text:?}"));
            }
            (true, true) => {
                wrong.push(format!("{layout}: said to be passed over, and the check sees it in {text:?}"));
            }
            _ => {}
        }
    }
    for (name, why) in passed_over {
        if why.trim().is_empty() {
            wrong.push(format!("{name}: say why the check passes it over"));
        }
        if !asked.iter().any(|(layout, _)| layout == name) {
            wrong.push(format!("{name}: said to be passed over, and not asked of this piece"));
        }
    }
    wrong
}

/// `piece` in each other layout that `read` may stand in, by the layout's name.
fn layouts(piece: &str, read: &str) -> Vec<(&'static str, String)> {
    assert_eq!(piece.matches(read).count(), 1, "{read} has to stand in the piece once: {piece}");
    let (before, after) = piece.split_once(read).unwrap_or_default();
    let mut asked = vec![
        ("next line", format!("{before}\n  {read}{after}")),
        ("block comment", format!("{before}/* why */ {read}{after}")),
        ("line comment", format!("{before}\n  // why, \"so\"\n  {read}{after}")),
        ("by a name", format!("{before}SAID{after}")),
    ];
    if let Some(said) = read.strip_prefix('"').and_then(|rest| rest.strip_suffix('"')) {
        // One character short, so that finding the rest does not pass for finding it.
        let mut short = said.to_owned();
        short.pop();
        asked.push(("backticks", format!("{before}`{said}`{after}")));
        asked.push(("put together", format!("{before}\"{short}\" + more{after}")));
    }
    if let Some(name) = called(before) {
        asked.push(("type arguments", format!("{name}<() => Size>({read}{after}")));
        asked.push(("no type arguments", format!("{name}({read}{after}")));
    }
    if let Some((others, end)) = is_a_value(before).then(|| rest_of_object(after)).flatten() {
        if !others.is_empty() {
            asked.push(("nested object between", format!("{before}{read}, {NESTED}{after}")));
        }
        asked.push(("nested object behind", format!("{before}{read}{others}, {NESTED} {end}")));
    }
    asked
}

/// `before` up to the name of the call whose `(` it ends with, that name included and its type arguments not.
fn called(before: &str) -> Option<&str> {
    let callee = before.trim_end().strip_suffix('(')?.trim_end();
    let name = if callee.ends_with('>') { before_types(callee)?.trim_end() } else { callee };
    name.ends_with(|c: char| c.is_alphanumeric() || "_$".contains(c)).then_some(name)
}

/// What stands before the type arguments `callee` ends with. The `>` of a function's type (`() => Size`) closes none.
fn before_types(callee: &str) -> Option<&str> {
    let mut open = 0_usize;
    for (at, c) in callee.char_indices().rev() {
        let before = callee.get(..at)?;
        match c {
            '>' if !before.ends_with('=') => open += 1,
            '<' => open = open.checked_sub(1)?,
            _ => {}
        }
        if open == 0 {
            return Some(before);
        }
    }
    None
}

/// Whether `before` ends with a key of an object and its `:`.
fn is_a_value(before: &str) -> bool {
    let Some(key) = before.trim_end().strip_suffix(':').map(str::trim_end) else { return false };
    let ahead = key.trim_end_matches(|c: char| c.is_alphanumeric() || "_$-\"'".contains(c));
    ahead.len() < key.len() && ahead.trim_end().ends_with(['{', ','])
}

/// The keys behind a value that `after` stands behind, without a comma at their end, and the rest from the `}` of their
/// object on. `None` where the value goes on or no `}` closes its object.
fn rest_of_object(after: &str) -> Option<(&str, &str)> {
    let (mut open, mut quote, mut escaped) = (0_usize, None, false);
    for (at, c) in after.char_indices() {
        match quote {
            Some(_) if escaped => escaped = false,
            Some(_) if c == '\\' => escaped = true,
            Some(end) if c == end => quote = None,
            None if "\"'`".contains(c) => quote = Some(c),
            None if "([{".contains(c) => open += 1,
            None if c == '}' && open == 0 => {
                let (others, end) = after.split_at(at);
                let others = others.trim_end().trim_end_matches(',');
                return (others.is_empty() || others.trim_start().starts_with(',')).then_some((others, end));
            }
            None if ")]}".contains(c) => open = open.checked_sub(1)?,
            _ => {}
        }
    }
    None
}

#[cfg(test)]
#[path = "scan_edges_scripts_tests.rs"]
mod tests;
