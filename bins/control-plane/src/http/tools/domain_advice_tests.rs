use weft_domain::{ProjectSlug, production_host};

use super::*;

/// The hosted Weft's settings: what it answered before the advice followed them, it answers still.
const HOSTED: OurDomains<'_> = OurDomains { platform: "weft.cx", previews: "preview.weft.cx" };

/// Someone's own control plane, whose previews are on a domain apart from its platform domain.
const OWN: OurDomains<'_> = OurDomains { platform: "apps.example.com", previews: "previews.example.net" };

fn refused(raw: &str, ours: OurDomains<'_>) -> String {
    advise(raw, ours, true).expect_err(raw)
}

#[test]
fn subdomain_gets_cname_advice() {
    let advice = advise("www.acme.io", HOSTED, true).unwrap();
    assert!(!advice.apex);
    assert_eq!(advice.recommended.dns.kind, "CNAME");
    assert_eq!(advice.recommended.dns.name, "www");
    assert_eq!(advice.zone, "acme.io");
    assert!(advice.can_have_public_certificate);
}

#[test]
fn apex_gets_a_record_advice() {
    let advice = advise("acme.io", HOSTED, true).unwrap();
    assert!(advice.apex);
    assert_eq!(advice.recommended.dns.kind, "A");
    assert_eq!(advice.recommended.dns.name, "@");
}

/// Captured from the hosted control plane's answers before its domains came from its settings.
#[test]
fn the_hosted_weft_answers_what_it_always_did() {
    let answer = |raw| serde_json::to_string(&advise(raw, HOSTED, true).unwrap()).unwrap();
    assert_eq!(
        answer("www.acme.io"),
        r#"{"domain":"www.acme.io","zone":"acme.io","apex":false,"can_have_public_certificate":true,"recommended":{"dns":{"type":"CNAME","name":"www","zone":"acme.io","value":"<project>-<scope>.weft.cx","note":"The address your production answers at on Weft, which stays when production moves to another server. Add the domain to the project and weft domains list <project> prints this record with that address in it."},"caa":[{"tag":"issue","value":"letsencrypt.org"},{"tag":"issuewild","value":"letsencrypt.org"}]},"https":"Weft issues certificates with Let's Encrypt over HTTP-01 once DNS points at the server. This tool never connects to your host.","looked_up":false}"#
    );
    assert_eq!(
        answer("acme.io"),
        r#"{"domain":"acme.io","zone":"acme.io","apex":true,"can_have_public_certificate":true,"recommended":{"dns":{"type":"A","name":"@","zone":"acme.io","value":"<server-public-ip>","note":"Apex names cannot be a CNAME. Point an A (and AAAA if you have IPv6) at the server that runs production. When production moves, update the record."},"caa":[{"tag":"issue","value":"letsencrypt.org"},{"tag":"issuewild","value":"letsencrypt.org"}]},"https":"Weft issues certificates with Let's Encrypt over HTTP-01 once DNS points at the server. This tool never connects to your host.","looked_up":false}"#
    );
    for name in ["shop.weft.sh", "shop-r7yy2576.weft.cx", "main--shop-r7yy2576.preview.weft.cx"] {
        assert_eq!(
            refused(name, HOSTED),
            format!("{name} is one of Weft's own domains: projects get those by name")
        );
    }
}

/// The tool sent people to `<project>.weft.sh`, where no app of theirs has answered since decision 0195, and then to
/// `<project>-<scope>.weft.cx` from every control plane, where only the hosted Weft's apps answer.
#[test]
fn a_subdomain_points_where_a_projects_production_answers() {
    let project = ProjectSlug::parse("shop").unwrap();
    for ours in [HOSTED, OWN] {
        let dns = advise("www.acme.io", ours, true).unwrap().recommended.dns;
        assert_eq!(dns.value, format!("<project>-<scope>.{}", ours.platform));
        let filled = dns.value.replace("<project>", "shop").replace("<scope>", "r7yy2576");
        assert_eq!(filled, production_host(&project, "r7yy2576", ours.platform));
        assert!(dns.note.contains("weft domains list <project>"), "{}", dns.note);
    }
}

#[test]
fn refuses_the_domains_this_control_plane_is_set_to_and_what_is_under_them() {
    for name in [
        "apps.example.com",
        "shop-r7yy2576.apps.example.com",
        "previews.example.net",
        "main--shop-r7yy2576.previews.example.net",
    ] {
        assert_eq!(
            refused(name, OWN),
            format!("{name} is one of Weft's own domains: projects get those by name")
        );
    }
    // The zones they are in are the operator's own, and stay a project's to ask for.
    assert!(advise("www.example.com", OWN, true).is_ok());
}

#[test]
fn refuses_wefts_own_names_on_every_control_plane_and_weft_cx_only_where_it_is_the_setting() {
    for name in ["weft.sh", "shop.weft.sh", "weft.page", "shop.weft.page"] {
        for ours in [HOSTED, OWN] {
            assert!(refused(name, ours).contains("one of Weft's own domains"), "{name}");
        }
    }
    for name in ["weft.cx", "shop.weft.cx"] {
        assert!(refused(name, HOSTED).contains("one of Weft's own domains"), "{name}");
        assert!(advise(name, OWN, true).is_ok(), "{name} is a domain like any other here");
    }
}

/// As `weft domains list` has it (decision 0064): a name nobody publishes resolves nowhere, so nothing can point at it.
#[test]
fn a_subdomain_points_at_the_server_where_weft_publishes_no_names() {
    let advice = advise("www.acme.io", OWN, false).unwrap();
    assert!(!advice.apex, "the field says what the name is, not which record it gets");
    let dns = advice.recommended.dns;
    assert_eq!((dns.kind, &*dns.name, &*dns.value), ("A", "www", "<server-public-ip>"));
    for said in ["does not publish its names", "the server that runs production", "production moves"] {
        assert!(dns.note.contains(said), "{said}: {}", dns.note);
    }
    let apex = advise("acme.io", OWN, false).unwrap();
    assert!(apex.apex);
    assert_eq!(apex.recommended.dns.note, advise("acme.io", OWN, true).unwrap().recommended.dns.note);
}

#[test]
fn reserved_tld_cannot_have_public_cert() {
    let advice = advise("www.shop.example", HOSTED, true).unwrap();
    // `.example` is reserved — can_have_public_certificate is false
    assert!(!advice.can_have_public_certificate);
    assert_eq!(
        advice.https,
        "No public authority issues certificates for this name: its ending is reserved for tests and local networks. Weft serves it over HTTP only. This tool never connects to your host."
    );
    assert!(advice.recommended.caa.is_empty(), "{:?}", advice.recommended.caa);
}
