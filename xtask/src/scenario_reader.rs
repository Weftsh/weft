//! Reads a feature file into the scenarios its runner makes of it: one for each `Scenario`, or for each row of an
//! outline's `Examples`, with all that decides how it runs.

/// A scenario, or one row of an outline's `Examples`.
#[derive(Debug, Clone)]
pub(crate) struct Scenario {
    /// The line of `Scenario:`, or of the row.
    pub(crate) line: usize,
    pub(crate) name: String,
    /// Its own and those of what it stands in, without the `@`.
    pub(crate) tags: Vec<String>,
    /// All that decides how it runs.
    pub(crate) is: Vec<String>,
    /// Those of its `Background`s first.
    pub(crate) steps: Vec<Step>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Step {
    /// `given`, `when` or `then`: an `And` is what the step before it is.
    pub(crate) kind: &'static str,
    pub(crate) text: String,
}

impl Scenario {
    pub(crate) fn named(&self, file: &str) -> String {
        format!("{file}:{} {}", self.line, self.name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Feature,
    Rule,
    Background,
    Scenario,
    Examples,
}

const KEYWORDS: [(&str, Kind); 9] = [
    ("Feature:", Kind::Feature),
    ("Rule:", Kind::Rule),
    ("Background:", Kind::Background),
    ("Scenario:", Kind::Scenario),
    ("Example:", Kind::Scenario),
    ("Scenario Outline:", Kind::Scenario),
    ("Scenario Template:", Kind::Scenario),
    ("Examples:", Kind::Examples),
    ("Scenarios:", Kind::Examples),
];

/// A keyword's line with all up to the next one's, from the first tag or comment above it.
#[derive(Debug)]
struct Part<'a> {
    kind: Kind,
    line: usize,
    name: &'a str,
    tags: Vec<String>,
    /// Without the rows of `Examples` below their header, which stand in `rows`, each with its line.
    lines: Vec<&'a str>,
    header: Option<&'a str>,
    rows: Vec<(usize, &'a str)>,
    steps: Vec<Step>,
}

impl Part<'_> {
    /// Its lines without the empty ones at its end, which come and go with what is below it.
    fn text(&self) -> String {
        self.lines.join("\n").trim_end().to_owned()
    }
}

fn parts(text: &str) -> Vec<Part<'_>> {
    let mut parts: Vec<Part<'_>> = Vec::new();
    // The tags and comments met since the last line that is neither: they are the next keyword's, if one follows.
    let mut above: Vec<&str> = Vec::new();
    let mut quotes: Option<&str> = None;
    for (line, raw) in (1..).zip(text.lines()) {
        let said = raw.trim();
        let quote = ["\"\"\"", "```"].into_iter().find(|quote| said.starts_with(quote));
        if quotes.is_none() && (said.starts_with(['@', '#']) || said.is_empty() && !above.is_empty()) {
            above.push(raw);
            continue;
        }
        let keyword = KEYWORDS.iter().find_map(|(word, kind)| Some((*kind, said.strip_prefix(word)?.trim())));
        if let (None, Some((kind, name))) = (quotes, keyword) {
            let tags = above.iter().map(|line| line.trim()).filter(|line| line.starts_with('@'));
            let tags = tags.flat_map(|line| line.split_whitespace().map_while(|tag| tag.strip_prefix('@')));
            let tags = tags.map(str::to_owned).collect();
            let mut lines = std::mem::take(&mut above);
            lines.push(raw);
            parts.push(Part {
                kind,
                line,
                name,
                tags,
                lines,
                header: None,
                rows: Vec::new(),
                steps: Vec::new(),
            });
            continue;
        }
        let Some(part) = parts.last_mut() else { continue };
        part.lines.append(&mut above);
        if quotes.is_none() && matches!(part.kind, Kind::Background | Kind::Scenario) {
            let before = part.steps.last().map_or("given", |step| step.kind);
            part.steps.extend(step(said, before));
        }
        match quotes {
            Some(open) if said.starts_with(open) => quotes = None,
            Some(_) => {}
            // A text may end on the line it began on.
            None => quotes = quote.filter(|quote| said.matches(quote).count() == 1),
        }
        let a_row = part.kind == Kind::Examples && said.starts_with('|');
        if a_row && part.header.is_some() {
            part.rows.push((line, raw));
        } else {
            part.header = part.header.or(a_row.then_some(raw));
            part.lines.push(raw);
        }
    }
    if let Some(last) = parts.last_mut() {
        last.lines.append(&mut above);
    }
    parts
}

/// The step that the line `said` is, if it is one.
fn step(said: &str, before: &'static str) -> Option<Step> {
    let words = [
        ("Given ", "given"),
        ("When ", "when"),
        ("Then ", "then"),
        ("And ", before),
        ("But ", before),
        ("* ", before),
    ];
    let (kind, text) = words.iter().find_map(|(word, kind)| Some((*kind, said.strip_prefix(word)?)))?;
    Some(Step { kind, text: text.trim().to_owned() })
}

/// What a scenario has from the feature or the rule it stands in.
#[derive(Debug, Clone, Default)]
struct Around {
    tags: Vec<String>,
    background: String,
    steps: Vec<Step>,
}

/// The scenarios of a feature file, by line.
pub(crate) fn read(text: &str) -> Vec<Scenario> {
    let (mut feature, mut rule) = (Around::default(), None::<Around>);
    let mut scenarios = Vec::new();
    let mut parts = parts(text).into_iter().peekable();
    while let Some(part) = parts.next() {
        match part.kind {
            Kind::Feature => feature.tags = part.tags,
            Kind::Rule => rule = Some(Around { tags: part.tags, ..Around::default() }),
            Kind::Background => {
                let around = rule.as_mut().unwrap_or(&mut feature);
                (around.background, around.steps) = (part.text(), part.steps);
            }
            Kind::Examples => {}
            Kind::Scenario => {
                let mut examples = Vec::new();
                while let Some(table) = parts.next_if(|next| next.kind == Kind::Examples) {
                    examples.push(table);
                }
                scenarios.extend(expand(&part, &examples, &[&feature, &rule.clone().unwrap_or_default()]));
            }
        }
    }
    scenarios
}

/// The scenario itself, or one for each row of its `Examples`, named as cucumber names it.
fn expand(part: &Part<'_>, examples: &[Part<'_>], around: &[&Around]) -> Vec<Scenario> {
    let mut is: Vec<String> =
        around.iter().flat_map(|around| [around.tags.join(" "), around.background.clone()]).collect();
    is.push(part.text());
    is.extend(examples.iter().map(Part::text));
    let tags: Vec<String> =
        around.iter().flat_map(|around| &around.tags).chain(&part.tags).cloned().collect();
    let steps = |filled: &dyn Fn(&str) -> String| {
        let own = part.steps.iter().map(|step| Step { kind: step.kind, text: filled(&step.text) });
        around.iter().flat_map(|around| around.steps.clone()).chain(own).collect()
    };
    if examples.is_empty() {
        let steps = steps(&str::to_owned);
        return vec![Scenario { line: part.line, name: part.name.to_owned(), tags, is, steps }];
    }
    let mut scenarios = Vec::new();
    for (at, table) in examples.iter().enumerate() {
        let header = cells(table.header.unwrap_or_default());
        for (line, row) in &table.rows {
            let cells = cells(row);
            let filled = |text: &str| {
                header
                    .iter()
                    .zip(&cells)
                    .fold(text.to_owned(), |text, (column, cell)| text.replace(&format!("<{column}>"), cell))
            };
            let tags = tags.iter().chain(&table.tags).cloned().collect();
            let is = is.iter().cloned().chain([at.to_string(), (*row).to_owned()]).collect();
            scenarios.push(Scenario {
                line: *line,
                name: filled(part.name),
                tags,
                is,
                steps: steps(&filled),
            });
        }
    }
    scenarios
}

/// The cells of a table's row; `\|` is a bar inside one.
fn cells(row: &str) -> Vec<String> {
    let row = row.trim().replace("\\|", "\0");
    let row = row.strip_prefix('|').unwrap_or(&row);
    let row = row.strip_suffix('|').unwrap_or(row);
    row.split('|').map(|cell| cell.trim().replace('\0', "|")).collect()
}
