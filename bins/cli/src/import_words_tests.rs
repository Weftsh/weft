use serde_json::json;
use weft_contracts::ImportReport;

use super::imported;

/// An import of storefront into a new project, with `more` laid over it.
fn report(more: serde_json::Value) -> ImportReport {
    let mut report = json!({
        "project": {
            "id": "prj_storefront", "name": "storefront", "repo": "acme/storefront", "production_branch": "main",
            "url": "https://storefront.weft.test", "created_at": 1
        },
        "created": true,
        "variables": ["DATABASE_URL"],
        "domains": ["www.storefront.com", "storefront.com"],
        "not_carried_over": []
    });
    if let (Some(report), serde_json::Value::Object(more)) = (report.as_object_mut(), more) {
        report.extend(more);
    }
    serde_json::from_value(report).unwrap()
}

const WWW: &str = r#"{"domain": "www.storefront.com", "url": "https://www.storefront.com", "records": [{"type": "CNAME", "name": "www", "zone": "storefront.com", "value": "storefront.weft.test"}]"#;

fn domain(status: &str) -> serde_json::Value {
    serde_json::from_str(&format!("{WWW}, {status}}}")).unwrap()
}

#[test]
fn walks_each_domain_from_where_it_points_now_after_deploying_production_first() {
    let apex = json!({"domain": "storefront.com", "url": "https://storefront.com", "status": "waiting"});
    let said = imported(&report(json!({
        "switch": [domain(r#""status": "elsewhere", "status_detail": "Vercel (cname.vercel-dns.com)""#), apex]
    })));
    let steps = said.split_once("The switch from Vercel:\n").unwrap().1;
    assert_eq!(
        steps,
        "  1. Deploy production first, so it answers once DNS points here: weft deploy storefront\n  2. \
         www.storefront.com points at Vercel (cname.vercel-dns.com): make it CNAME www storefront.weft.test at the DNS \
         provider for storefront.com.\n  3. storefront.com has no record yet: make its record once storefront runs on a \
         server (`weft domains list storefront` shows it then).\nWeft takes each domain's certificate as soon as its \
         record resolves. `weft domains list storefront` says when each is live."
    );
    assert!(!said.contains("Deploy it with"), "the first step says to deploy: {said}");
}

#[test]
fn says_a_domain_already_pointing_here_needs_nothing_more() {
    let said = imported(&report(json!({"switch": [domain(r#""status": "live""#)]})));
    assert!(said.ends_with("2. www.storefront.com points here already, and is live."), "{said}");
    assert!(!said.contains("takes each domain's certificate"), "every domain is live: {said}");
}

#[test]
fn names_the_record_alone_where_the_control_plane_checks_no_domains() {
    let said = imported(&report(json!({"switch": [domain(r#""url": "https://www.storefront.com""#)]})));
    assert!(said.contains("2. www.storefront.com: make CNAME www storefront.weft.test at the DNS provider for storefront.com.\n"), "{said}");
}

#[test]
fn with_no_domain_to_switch_says_only_to_deploy() {
    let said = imported(&report(json!({"domains": []})));
    assert!(said.ends_with("Deploy it with `weft deploy storefront`."), "{said}");
    assert!(!said.contains("The switch from Vercel"), "{said}");
}

#[test]
fn a_domain_behind_cloudflare_is_made_at_cloudflare_with_the_proxy_off() {
    let said = imported(&report(json!({"switch": [domain(r#""status": "cloudflare""#)]})));
    assert!(
        said.contains(
            "2. www.storefront.com resolves to Cloudflare, which Weft cannot see past: make CNAME www \
             storefront.weft.test at the DNS provider for storefront.com, with Cloudflare's proxy off until it is \
             live.\n"
        ),
        "{said}"
    );
}
