//! Just enough XML for Route 53's answers, over xmlparser's tokens: elements, their text and their children;
//! attributes, namespaces and comments are passed over. And escaping for the one request Weft writes.

use xmlparser::{ElementEnd, Token, Tokenizer};

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Element {
    pub(crate) name: String,
    pub(crate) text: String,
    pub(crate) children: Vec<Element>,
}

impl Element {
    /// The first child called `name`.
    pub(crate) fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|c| c.name == name)
    }

    /// Every child called `name`.
    pub(crate) fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> {
        self.children.iter().filter(move |c| c.name == name)
    }

    /// The element down `path`, one child name at a time.
    pub(crate) fn at(&self, path: &[&str]) -> Option<&Element> {
        path.iter().try_fold(self, |element, name| element.child(name))
    }

    /// The text of the child called `name`, trimmed.
    pub(crate) fn text_of(&self, name: &str) -> Option<&str> {
        self.child(name).map(|c| c.text.trim())
    }
}

/// The document's root element.
pub(crate) fn parse(document: &str) -> Result<Element, String> {
    let mut open: Vec<Element> = Vec::new();
    let mut root = None;
    for token in Tokenizer::from(document) {
        match token.map_err(|e| e.to_string())? {
            Token::ElementStart { local, .. } => {
                open.push(Element { name: local.as_str().to_owned(), ..Element::default() });
            }
            Token::ElementEnd { end: ElementEnd::Close(..) | ElementEnd::Empty, .. } => {
                let done = open.pop().ok_or("a closing tag with nothing open")?;
                match open.last_mut() {
                    Some(parent) => parent.children.push(done),
                    None => root = Some(done),
                }
            }
            Token::Text { text } => {
                if let Some(current) = open.last_mut() {
                    current.text.push_str(&unescape(text.as_str()));
                }
            }
            Token::Cdata { text, .. } => {
                if let Some(current) = open.last_mut() {
                    current.text.push_str(text.as_str());
                }
            }
            _ => {}
        }
    }
    root.ok_or_else(|| "no element".to_owned())
}

/// `text` safe inside an element.
pub(crate) fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        let Some(end) = from.find(';') else {
            out.push_str(from);
            rest = "";
            break;
        };
        let (entity, after) = from.split_at(end + 1);
        let name = entity.trim_start_matches('&').trim_end_matches(';');
        let named = match name {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => name
                .strip_prefix("#x")
                .map(|hex| u32::from_str_radix(hex, 16))
                .or_else(|| name.strip_prefix('#').map(str::parse))
                .and_then(Result::ok)
                .and_then(char::from_u32),
        };
        match named {
            Some(c) => out.push(c),
            None => out.push_str(entity),
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_elements_their_text_and_children() {
        let doc = r#"<?xml version="1.0"?>
<ListResourceRecordSetsResponse xmlns="https://route53.amazonaws.com/doc/2013-04-01/">
  <ResourceRecordSets>
    <ResourceRecordSet><Name>shop.weft.example.</Name><Type>TXT</Type><TTL>60</TTL>
      <ResourceRecords><ResourceRecord><Value>&quot;kept &amp; marked&quot;</Value></ResourceRecord></ResourceRecords>
    </ResourceRecordSet>
    <ResourceRecordSet><Name>www.weft.example.</Name><Type>A</Type><TTL>300</TTL><ResourceRecords/></ResourceRecordSet>
  </ResourceRecordSets>
  <IsTruncated>false</IsTruncated>
</ListResourceRecordSetsResponse>"#;
        let root = parse(doc).unwrap();
        assert_eq!(root.name, "ListResourceRecordSetsResponse");
        let sets: Vec<&Element> =
            root.child("ResourceRecordSets").unwrap().all("ResourceRecordSet").collect();
        assert_eq!(sets.len(), 2);
        assert_eq!(sets[0].text_of("Name"), Some("shop.weft.example."));
        assert_eq!(
            sets[0].at(&["ResourceRecords", "ResourceRecord"]).unwrap().text_of("Value"),
            Some("\"kept & marked\"")
        );
        assert_eq!(sets[1].child("ResourceRecords").unwrap().children, []);
        assert_eq!(root.text_of("IsTruncated"), Some("false"));
    }

    #[test]
    fn escapes_what_it_writes_and_reads_it_back() {
        let text = "\"Kept by Weft: <app's> & more\"";
        let root = parse(&format!("<Value>{}</Value>", escape(text))).unwrap();
        assert_eq!(root.text, text);
        assert_eq!(unescape("&#65;&#x42;&unknown; &"), "AB&unknown; &");
    }

    #[test]
    fn says_why_a_document_cannot_be_read() {
        assert!(parse("").is_err());
        assert!(parse("<a><b></a>").is_err());
    }
}
