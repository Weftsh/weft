//! What the CLI says of custom domains: the record each needs (decision 0064), when one is added and in the list.

use weft_contracts::{DomainList, DomainRecord, DomainView};
use weft_domain::DomainStatus;

use crate::tables::columns;

/// The record rows, in columns: `CNAME  www  shop.weft.sh`.
fn rows(records: &[&DomainRecord]) -> Vec<String> {
    let kind_width = records.iter().map(|r| r.kind.len()).max().unwrap_or(0);
    let name_width = records.iter().map(|r| r.name.len()).max().unwrap_or(0);
    records.iter().map(|r| format!("{:<kind_width$}  {:<name_width$}  {}", r.kind, r.name, r.value)).collect()
}

pub(crate) fn added(project: &str, domain: &DomainView) -> String {
    let standing = said(domain).map(|said| format!("\n{said}")).unwrap_or_default();
    let Some(zone) = domain.records.first().map(|r| r.zone.as_str()) else {
        return format!(
            "Added {} to {project}. {project} runs on no server yet, so there is no address to point {} at: `weft \
             domains list {project}` shows the record to make once it does.{standing}",
            domain.domain, domain.domain
        );
    };
    let records: Vec<&DomainRecord> = domain.records.iter().collect();
    let made = rows(&records).iter().map(|row| format!("  {row}")).collect::<Vec<_>>().join("\n");
    let each = if records.len() == 1 { "this record" } else { "these records" };
    format!(
        "Added {} to {project}. Make {each} at the DNS provider for {zone}:\n{made}\nProduction answers on {} once \
         it resolves.{standing}",
        domain.domain, domain.url
    )
}

/// Where `domain` stands, in a sentence, where it was checked (decision 0098).
fn said(domain: &DomainView) -> Option<String> {
    let status = domain.status.as_deref()?;
    Some(DomainStatus::from_word(status, domain.status_detail.as_deref())?.said())
}

pub(crate) fn list(project: &str, list: &DomainList) -> String {
    if list.domains.is_empty() {
        return format!(
            "{project} has no custom domains. Add one with `weft domains add {project} <domain>`."
        );
    }
    // A STATUS column only where domains were checked.
    let checked = list.domains.iter().any(|d| d.status.is_some());
    let waiting = DomainRecord {
        kind: "-".to_owned(),
        name: "-".to_owned(),
        zone: String::new(),
        value: format!("once {project} runs on a server"),
    };
    // A row per record, the domain on each; a domain with none yet says what it waits for.
    let rows: Vec<Vec<String>> = list
        .domains
        .iter()
        .flat_map(|d| {
            let records: Vec<&DomainRecord> =
                if d.records.is_empty() { vec![&waiting] } else { d.records.iter().collect() };
            records.into_iter().map(move |r| {
                let status = checked.then(|| d.status.clone().unwrap_or_else(|| "-".to_owned()));
                std::iter::once(d.domain.clone())
                    .chain(status)
                    .chain([r.kind.clone(), r.name.clone(), r.value.clone()])
                    .collect()
            })
        })
        .collect();
    let header: &[&str] = if checked {
        &["DOMAIN", "STATUS", "TYPE", "NAME", "VALUE"]
    } else {
        &["DOMAIN", "TYPE", "NAME", "VALUE"]
    };
    // Under the table, what each domain not yet live is waiting for.
    let notes: Vec<String> = list
        .domains
        .iter()
        .filter(|d| d.status.as_deref() != Some("live"))
        .filter_map(|d| Some(format!("{}: {}", d.domain, said(d)?)))
        .collect();
    let table = columns(header, &rows);
    if notes.is_empty() { table } else { format!("{table}\n\n{}", notes.join("\n")) }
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
        DomainView {
            domain: name.to_owned(),
            url: format!("https://{name}"),
            records,
            status: None,
            status_detail: None,
        }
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
            target: None,
        };
        assert_eq!(
            super::list("shop", &list),
            "DOMAIN            TYPE   NAME  VALUE\nwww.shop.example  CNAME  www   shop.weft.sh\nshop.example      -      \
             -     once shop runs on a server"
        );
    }

    fn checked(mut view: DomainView, status: &str, detail: Option<&str>) -> DomainView {
        view.status = Some(status.to_owned());
        view.status_detail = detail.map(str::to_owned);
        view
    }

    #[test]
    fn says_where_a_domain_stands_once_it_is_added() {
        let cname = domain("www.shop.com", vec![record("CNAME", "www", "shop.com", "shop.weft.sh")]);
        let elsewhere = checked(cname, "elsewhere", Some("Vercel (cname.vercel-dns.com)"));
        assert!(
            added("shop", &elsewhere).ends_with(
                "once it resolves.\nIt points at Vercel (cname.vercel-dns.com): change it to the record shown."
            ),
            "{}",
            added("shop", &elsewhere)
        );
    }

    #[test]
    fn lists_where_each_domain_stands_and_what_each_not_live_waits_for() {
        let live = checked(
            domain("www.shop.com", vec![record("CNAME", "www", "shop.com", "shop.weft.sh")]),
            "live",
            None,
        );
        let both =
            vec![record("A", "@", "shop.com", "95.217.0.1"), record("AAAA", "@", "shop.com", "2a01:4f9::1")];
        let waiting = checked(
            domain("shop.com", both),
            "certificate",
            Some("HTTPS at 95.217.0.1 has no certificate for shop.com yet"),
        );
        let list = DomainList { domains: vec![live, waiting], target: None };
        assert_eq!(
            super::list("shop", &list),
            "DOMAIN        STATUS       TYPE   NAME  VALUE\n\
             www.shop.com  live         CNAME  www   shop.weft.sh\n\
             shop.com      certificate  A      @     95.217.0.1\n\
             shop.com      certificate  AAAA   @     2a01:4f9::1\n\n\
             shop.com: It points at production; its certificate is not served yet (HTTPS at 95.217.0.1 has no \
             certificate for shop.com yet)."
        );
    }
}
