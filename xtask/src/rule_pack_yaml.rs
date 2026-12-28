//! What a YAML file of the rule pack says, with its lines and its comments: `# Let off "bound": <why>` is a comment. The
//! pack was read line by line once, by the layout its author had in front of them, and a case laid out another way was
//! passed over without a word (#1742, #1765).

use std::collections::BTreeMap;
use std::ops::Range;

use granit_parser::{Event, Parser, Placement, ScalarStyle, Span, StructureStyle};

use crate::Result;

/// A mapping, a list or a text of a YAML file.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Node {
    /// The line it begins on: of a text under `|`, the one with the `|`.
    pub(super) line: usize,
    /// The comments above it, without their `#`. Those above a list or a mapping are above its first item or key too.
    pub(super) above: Vec<String>,
    /// The comment at the end of the line it begins on.
    pub(super) beside: Option<String>,
    /// Where a text is written in the file, with its quotes or its `|`, or the alias that stands for it. Of a list or a
    /// mapping, only where it begins.
    pub(super) bytes: Range<usize>,
    pub(super) held: Held,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Held {
    Mapping(Vec<(Node, Node)>),
    List(Vec<Node>),
    /// Its value, without quotes or indent: empty where it is left out.
    Text(String),
}

impl Node {
    /// What stands under `key`, where this is a mapping that has it.
    pub(super) fn at(&self, key: &str) -> Option<&Node> {
        let Held::Mapping(pairs) = &self.held else { return None };
        pairs.iter().find_map(|(name, value)| (name.text() == Some(key)).then_some(value))
    }

    /// What stands under `key`, where this is a mapping that has it and nothing else.
    pub(super) fn only(&self, key: &str) -> Option<&Node> {
        let Held::Mapping(pairs) = &self.held else { return None };
        if pairs.len() == 1 { self.at(key) } else { None }
    }

    pub(super) fn items(&self) -> Option<&[Node]> {
        if let Held::List(items) = &self.held { Some(items) } else { None }
    }

    pub(super) fn text(&self) -> Option<&str> {
        if let Held::Text(text) = &self.held { Some(text) } else { None }
    }
}

/// Reads `yaml`, the whole text of a file. What it does not read is an error that names the line.
pub(super) fn read(yaml: &str) -> Result<Node> {
    let events = Parser::new_from_str(yaml).collect::<std::result::Result<Vec<_>, _>>();
    let events = events.map_err(|error| format!("line {}: {}", error.marker().line(), error.info()))?;
    let mut documents = events.iter().filter(|(event, _)| matches!(event, Event::DocumentStart { .. }));
    if let Some((_, second)) = documents.nth(1) {
        return Err(format!("line {}: a second document is not read", second.start.line()).into());
    }
    let beside = events.iter().filter_map(|(event, span)| match event {
        Event::Comment { value, placement: Placement::Right, .. } => {
            Some((span.start.line(), value.to_string()))
        }
        _ => None,
    });
    let beside = beside.collect();
    let (above, named) = (Vec::new(), BTreeMap::new());
    let mut reader = Reader { yaml, events: events.into_iter(), beside, above, ended: 0, named };
    Ok(reader.next()?.ok_or("line 1: there is nothing in it")?)
}

struct Reader<'yaml> {
    yaml: &'yaml str,
    events: std::vec::IntoIter<(Event<'yaml>, Span)>,
    /// The comment at the end of each line that has one behind something else.
    beside: BTreeMap<usize, String>,
    /// The comments that stand above what comes next.
    above: Vec<String>,
    /// Where the last text or bracket ended: a comment at the end of that line is not above what comes next. One behind
    /// a `-` alone is.
    ended: usize,
    /// What each anchor stands for.
    named: BTreeMap<usize, Node>,
}

impl Reader<'_> {
    /// The next mapping, list or text, whole: none where the one around it ends.
    fn next(&mut self) -> Result<Option<Node>> {
        while let Some((event, span)) = self.events.next() {
            let line = span.start.line();
            let place = || format!("line {line}: the parser does not say where it stands");
            let mut bytes = span.byte_range().ok_or_else(place)?;
            let (line, held, above, anchor) = match event {
                Event::StreamStart { .. } | Event::DocumentStart { .. } => continue,
                Event::Comment { value, .. } => {
                    if line > self.ended || !self.beside.contains_key(&line) {
                        self.above.push(value.into_owned());
                    }
                    continue;
                }
                Event::Scalar { value, style, anchor_id, .. } => {
                    let header = self.header(&style, span)?;
                    if let Some((_, start)) = header {
                        // Up to its last word: the end of that line is not taken.
                        let written = self.yaml.get(start..bytes.end).ok_or_else(place)?;
                        bytes = start..start + written.trim_end().len();
                    }
                    let header = header.map(|(line, _)| line);
                    self.ended = header.unwrap_or(span.end.line());
                    let left_out = matches!(style, ScalarStyle::Plain { implicit: true, .. });
                    let text = if left_out { String::new() } else { value.into_owned() };
                    let above = std::mem::take(&mut self.above);
                    (header.unwrap_or(line), Held::Text(text), above, anchor_id)
                }
                Event::SequenceStart { style, anchor_id, .. } => {
                    let above = self.opened(style, line);
                    let mut items = Vec::new();
                    while let Some(item) = self.next()? {
                        items.push(item);
                    }
                    (line, Held::List(items), above, anchor_id)
                }
                Event::MappingStart { style, anchor_id, .. } => {
                    let above = self.opened(style, line);
                    (line, Held::Mapping(self.pairs()?), above, anchor_id)
                }
                Event::Alias { anchor_id, .. } => {
                    self.ended = line;
                    let named = self.named.get(&anchor_id).cloned();
                    let named =
                        named.ok_or_else(|| format!("line {line}: an alias within its own anchor"))?;
                    // The lines are the anchor's, the comments those that stand here.
                    let (above, beside) = (std::mem::take(&mut self.above), self.beside.get(&line).cloned());
                    return Ok(Some(Node { above, beside, bytes, ..named }));
                }
                Event::SequenceEnd { .. } | Event::MappingEnd { .. } => {
                    // Only one in brackets has an end that is written.
                    if !span.is_empty() {
                        self.ended = span.end.line();
                        self.above.clear();
                    }
                    return Ok(None);
                }
                Event::DocumentEnd { .. } | Event::StreamEnd { .. } => return Ok(None),
                other => return Err(format!("line {line}: {other:?} is not read").into()),
            };
            let node = Node { line, above, beside: self.beside.get(&line).cloned(), bytes, held };
            if anchor != 0 {
                self.named.insert(anchor, node.clone());
            }
            return Ok(Some(node));
        }
        Ok(None)
    }

    /// The keys and values of a mapping that has begun.
    fn pairs(&mut self) -> Result<Vec<(Node, Node)>> {
        let mut pairs = Vec::new();
        while let Some(key) = self.next()? {
            if key.text() == Some("<<") {
                return Err(format!("line {}: a merge key (`<<`) is not read", key.line).into());
            }
            let value = self.next()?.ok_or_else(|| format!("line {}: a key without a value", key.line))?;
            pairs.push((key, value));
        }
        Ok(pairs)
    }

    /// The comments above a list or a mapping that begins on `line`. In brackets they are its own; else its first item
    /// stands on that line too, and has them as well.
    fn opened(&mut self, style: StructureStyle, line: usize) -> Vec<String> {
        if matches!(style, StructureStyle::Flow) {
            self.ended = line;
            return std::mem::take(&mut self.above);
        }
        self.above.clone()
    }

    /// The line with the `|` or `>` of a text that has one, and where that stands: the parser begins such a text on the
    /// line below.
    fn header(&self, style: &ScalarStyle, span: Span) -> Result<Option<(usize, usize)>> {
        let (ScalarStyle::Literal { syntax, .. } | ScalarStyle::Folded { syntax, .. }) = style else {
            return Ok(None);
        };
        let line = span.start.line();
        let between = syntax.zip(span.start.byte_offset()).and_then(|(syntax, start)| {
            let header = start.checked_sub(usize::try_from(syntax.header_bytes_before_span).ok()?)?;
            Some((header, self.yaml.get(header..start)?))
        });
        let (header, between) =
            between.ok_or_else(|| format!("line {line}: a text without its `|` or `>`"))?;
        Ok(Some((line.saturating_sub(between.matches('\n').count()), header)))
    }
}

#[cfg(test)]
#[path = "rule_pack_yaml_tests.rs"]
mod tests;
