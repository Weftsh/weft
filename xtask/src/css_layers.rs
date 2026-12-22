//! Where a package styles its pages with Tailwind, no style sheet of its has an element's rule outside a cascade
//! layer. Tailwind keeps its utilities in one, and a rule in no layer beats every rule in one, whatever either names:
//! a `button { background: transparent }` once took the look of every button, checkbox and radio in the dashboard, and
//! no test failed (#55). A rule for a class of its own reaches only what carries it, so it may stand anywhere.

use std::path::Path;

/// What may stand outside a layer though it names no class: the page itself.
const THE_PAGE: [&str; 2] = [":root", "body"];

/// The at-rules whose blocks hold no rule in no layer: a layer's own, a utility's (Tailwind puts it in its layer), and
/// an animation's steps, which read like elements (`from`, `to`).
const SHELTERS: [&str; 3] = ["@layer", "@utility", "@keyframes"];

pub(crate) fn violations(root: &Path, files: &[String]) -> Vec<String> {
    let sheets: Vec<(&str, String)> = files
        .iter()
        .filter(|file| file.starts_with("web/") && file.ends_with(".css"))
        .filter_map(|file| Some((file.as_str(), std::fs::read_to_string(root.join(file)).ok()?)))
        .collect();
    let with_tailwind: Vec<&str> =
        sheets.iter().filter(|(_, sheet)| imports_tailwind(sheet)).map(|(file, _)| package(file)).collect();
    let mut found = Vec::new();
    for (file, sheet) in sheets.iter().filter(|(file, _)| with_tailwind.contains(&package(file))) {
        found.extend(outside_a_layer(sheet).into_iter().map(|(line, selector)| {
            format!(
                "{file}:{line}: `{selector}` in no layer beats every Tailwind utility on what it matches: put the rule in \
                 `@layer base {{ ... }}`, or give it a class of its own"
            )
        }));
    }
    found
}

fn imports_tailwind(sheet: &str) -> bool {
    sheet.lines().any(|line| line.trim_start().starts_with("@import") && line.contains("tailwindcss"))
}

/// `web/dashboard` of `web/dashboard/app/globals.css`: the sheets of a package style the same pages.
fn package(file: &str) -> &str {
    file.match_indices('/').nth(1).and_then(|(at, _)| file.get(..at)).unwrap_or(file)
}

/// Each selector in no layer that names no class or id of its own, with its line.
fn outside_a_layer(sheet: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    // For each block open here, whether what is in it is in no layer.
    let mut open: Vec<bool> = Vec::new();
    let mut words = String::new();
    let (mut line, mut began) = (1, 1);
    let mut quote = None;
    let mut chars = sheet.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\n' {
            line += 1;
        }
        if quote.is_some() || c == '"' || c == '\'' {
            quote = if quote == Some(c) { None } else { quote.or(Some(c)) };
            words.push(c);
            continue;
        }
        match c {
            '/' if chars.peek() == Some(&'*') => {
                let mut before = ' ';
                for c in chars.by_ref().skip(1) {
                    if c == '\n' {
                        line += 1;
                    }
                    if before == '*' && c == '/' {
                        break;
                    }
                    before = c;
                }
            }
            '{' => {
                let named = words.trim();
                let bare = open.last().copied().unwrap_or(true) && !SHELTERS.contains(&at_rule(named));
                if bare && !named.starts_with('@') {
                    found.extend(selectors(named).filter(|one| of_an_element(one)).map(|one| (began, one)));
                }
                open.push(bare);
                words.clear();
            }
            '}' => {
                open.pop();
                words.clear();
            }
            ';' => words.clear(),
            _ => {
                if words.trim().is_empty() {
                    began = line;
                }
                words.push(c);
            }
        }
    }
    found
}

/// `@layer` of `@layer base`, and of a selector nothing.
fn at_rule(named: &str) -> &str {
    let end =
        named.find(|c: char| !(c.is_ascii_alphanumeric() || c == '@' || c == '-')).unwrap_or(named.len());
    named.get(..end).filter(|word| word.starts_with('@')).unwrap_or_default()
}

/// The selectors of a list, apart at the commas that are not inside a selector's own brackets.
fn selectors(list: &str) -> impl Iterator<Item = String> + '_ {
    let mut depth = 0i32;
    list.split(move |c: char| {
        depth += i32::from(c == '(' || c == '[') - i32::from(c == ')' || c == ']');
        c == ',' && depth == 0
    })
    .map(|one| one.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Whether what a selector matches in the end is any element of a kind (`button`, `.card a`, `[disabled]`, `*`), not
/// one that carries a class or id it names. `&` is the rule around it, judged there.
fn of_an_element(selector: &str) -> bool {
    let mut depth = 0i32;
    let bare: String = selector
        .chars()
        .filter(|&c| {
            depth += i32::from(c == '(' || c == '[');
            let outside = depth == 0;
            depth -= i32::from(c == ')' || c == ']');
            outside
        })
        .collect();
    let matched = bare.split([' ', '>', '+', '~']).rfind(|part| !part.is_empty()).unwrap_or_default();
    !matched.contains(['.', '#', '&']) && !THE_PAGE.contains(&matched)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rule of #55, word for word.
    const OF_55: &str = "@import \"tailwindcss\";

/* Button UA reset (WEF-84): strip ButtonFace gray and outset borders before Tailwind / @weft/ui paint. */
button {
  appearance: none;
  -webkit-appearance: none;
  margin: 0;
  background: transparent;
  border: none;
  color: inherit;
  font: inherit;
  cursor: pointer;
}

button:disabled {
  cursor: not-allowed;
}
";

    fn names(sheet: &str) -> Vec<String> {
        outside_a_layer(sheet).into_iter().map(|(_, selector)| selector).collect()
    }

    #[test]
    fn refuses_the_button_reset_that_took_the_dashboards_look_away() {
        assert_eq!(outside_a_layer(OF_55), [(4, "button".to_owned()), (15, "button:disabled".to_owned())]);
        let in_a_layer = OF_55.replacen("button {", "@layer base {\nbutton {", 1) + "}\n";
        assert!(names(&in_a_layer).is_empty(), "the same rules in a layer lose to a utility");
    }

    #[test]
    fn lets_the_page_an_animation_and_a_class_of_its_own_stand_in_no_layer() {
        let sheet = ":root { --card: #fff; }
            @theme inline { --color-card: var(--card); }
            @media (prefers-color-scheme: dark) { :root { --card: #000; } }
            @keyframes in { from { opacity: 0 } 50% { opacity: .5 } to { opacity: 1 } }
            @utility tab { &:hover { color: red } }
            @font-face { font-family: \"a{b\"; src: url(\"a;b\") }
            body, .card, button.quiet:hover, .menu > .row::before { color: red; &:focus { color: blue } }";
        assert!(names(sheet).is_empty(), "{:?}", names(sheet));
    }

    #[test]
    fn finds_an_elements_rule_however_it_is_written() {
        let sheet = "a, .card, input:where([type='a,b'], .c) { color: red }
            @media print { .card button { color: red } }
            @supports (display: grid) { * { margin: 0 } }
            .card { color: red; & > a { color: blue } summary { color: blue } }
            [type=\"checkbox\"]:not(.plain) { border: 0 }
            /* button { */ .menu { color: red }";
        assert_eq!(
            names(sheet),
            [
                "a",
                "input:where([type='a,b'], .c)",
                ".card button",
                "*",
                "& > a",
                "summary",
                "[type=\"checkbox\"]:not(.plain)",
            ]
        );
    }

    #[test]
    fn judges_every_sheet_of_a_package_with_tailwind_and_no_other() {
        let root = std::env::temp_dir().join(format!("weft-css-layers-{}", std::process::id()));
        let sheets = [
            ("web/dashboard/app/globals.css", "@layer ui-sdk;\n@import \"tailwindcss\";\n"),
            ("web/dashboard/src/chart.css", "svg {\n  color: red;\n}\n"),
            ("web/site/src/styles/site.css", "a {\n  color: red;\n}\n"),
        ];
        for (file, sheet) in sheets {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, sheet).unwrap();
        }
        let found = violations(&root, &sheets.map(|(file, _)| file.to_owned()));
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with("web/dashboard/src/chart.css:1: `svg` in no layer"), "{found:?}");
    }
}
