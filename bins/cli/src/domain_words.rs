//! What the CLI says of custom domains: the record each needs (decision 0064), when one is added and in the list.

use weft_contracts::{DomainList, DomainRecord, DomainView};

/// The record rows, in columns: `CNAME  www  shop.weft.sh`.
fn rows(records: &[&DomainRecord]) -> Vec<String> {
    let kind_width = records.iter().map(|r| r.kind.len()).max().unwrap_or(0);
    let name_width = records.iter().map(|r| r.name.len()).max().unwrap_or(0);
    records.iter().map(|r| format!("{:<kind_width$}  {:<name_width$}  {}", r.kind, r.name, r.value)).collect()
}

pub(crate) fn added(project: &str, domain: &DomainView) -> String {
    let Some(zone) = domain.records.first().map(|r| r.zone.as_str()) else {
        return format!(
            "Added {} to {project}. {project} runs on no server yet, so there is no address to point {} at: `weft \
             domains list {project}` shows the record to make once it does.",
            domain.domain, domain.domain
        );
    };
    let records: Vec<&DomainRecord> = domain.records.iter().collect();
    let made = rows(&records).iter().map(|row| format!("  {row}")).collect::<Vec<_>>().join("\n");
    let each = if records.len() == 1 { "this record" } else { "these records" };
    format!(
        "Added {} to {project}. Make {each} at the DNS provider for {zone}:\n{made}\nProduction answers on {} once \
         it resolves.",
        domain.domain, domain.url
    )
}

pub(crate) fn list(project: &str, list: &DomainList) -> String {
    if list.domains.is_empty() {
        return format!(
            "{project} has no custom domains. Add one with `weft domains add {project} <domain>`."
        );
    }
    let waiting = DomainRecord {
        kind: "-".to_owned(),
        name: "-".to_owned(),
        zone: String::new(),
        value: format!("once {project} runs on a server"),
    };
    // A row per record, the domain on each; a domain with none yet says what it waits for.
    let lines: Vec<(&str, &DomainRecord)> = list
        .domains
        .iter()
        .flat_map(|d| match d.records.is_empty() {
            true => vec![(d.domain.as_str(), &waiting)],
            false => d.records.iter().map(|r| (d.domain.as_str(), r)).collect(),
        })
        .collect();
    let header = DomainRecord {
        kind: "TYPE".to_owned(),
        name: "NAME".to_owned(),
        zone: String::new(),
        value: "VALUE".to_owned(),
    };
    let records: Vec<&DomainRecord> = std::iter::once(&header).chain(lines.iter().map(|(_, r)| *r)).collect();
    let domains: Vec<&str> = std::iter::once("DOMAIN").chain(lines.iter().map(|(d, _)| *d)).collect();
    let width = domains.iter().map(|d| d.len()).max().unwrap_or(0);
    domains
        .iter()
        .zip(rows(&records))
        .map(|(domain, row)| format!("{domain:<width$}  {row}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(kind: &str, name: &str, zone: &str, value: &str) -> DomainRecord {
        DomainRecord {
            kind: kind.to_owned(),
            name: name.to_owned(),
            zone: zone.to_owned(),
            value: value.to_owned(),
        }
    }

    fn domain(name: &str, records: Vec<DomainRecord>) -> DomainView {
        DomainView { domain: name.to_owned(), url: format!("https://{name}"), records }
    }

    #[test]
    fn says_the_record_to_make_and_where_when_a_domain_is_added() {
        let cname = domain("www.shop.example", vec![record("CNAME", "www", "shop.example", "shop.weft.sh")]);
        assert_eq!(
            added("shop", &cname),
            "Added www.shop.example to shop. Make this record at the DNS provider for shop.example:\n  CNAME  www  \
             shop.weft.sh\nProduction answers on https://www.shop.example once it resolves."
        );
        let both = domain(
            "shop.example",
            vec![
                record("A", "@", "shop.example", "95.217.0.1"),
                record("AAAA", "@", "shop.example", "2a01:4f9::1"),
            ],
        );
        assert!(added("shop", &both).contains("these records at the DNS provider for shop.example:\n  A     @  95.217.0.1\n  AAAA  @  2a01:4f9::1\n"));
    }

    #[test]
    fn says_when_there_is_nothing_to_point_a_domain_at_yet() {
        assert_eq!(
            added("shop", &domain("shop.example", vec![])),
            "Added shop.example to shop. shop runs on no server yet, so there is no address to point shop.example at: \
             `weft domains list shop` shows the record to make once it does."
        );
    }

    #[test]
    fn lists_each_domain_with_its_record_in_columns() {
        let list = DomainList {
            domains: vec![
                domain("www.shop.example", vec![record("CNAME", "www", "shop.example", "shop.weft.sh")]),
                domain("shop.example", vec![]),
            ],
        };
        assert_eq!(
            super::list("shop", &list),
            "DOMAIN            TYPE   NAME  VALUE\nwww.shop.example  CNAME  www   shop.weft.sh\nshop.example      -      \
             -     once shop runs on a server"
        );
    }
}
