use weft_testkit::own_authority::OwnAuthority;
use weft_testkit::traced;

use super::*;

/// Whoever holds the named authority can read these calls, and the file may have been named for webhooks alone.
#[test]
fn warns_once_that_the_named_authority_is_what_calls_to_vendors_go_by() {
    let vendor = OwnAuthority::start(|_| (200, "{}"));
    let trust = of(Some(&vendor.file()));
    // Two vendors' clients, made of the one trust.
    let (one, other) = (trust.agent(|config| config), trust.agent(|config| config));
    let ((), events) = traced(|| {
        for client in [&one, &other, &one] {
            client.get(&vendor.url).call().unwrap();
        }
    });
    let warned: Vec<_> = events.iter().filter(|event| event.message().contains("SSL_CERT_FILE")).collect();
    let [warning] = warned.as_slice() else { panic!("one warning: {warned:?}") };
    assert_eq!(warning.level, "WARN");
    assert_eq!(warning.fields.get("file"), Some(&vendor.file().display().to_string()));
    assert!(warning.message().contains("can read these calls and change their answers"), "{warning:?}");
}

#[test]
fn an_empty_setting_names_no_file() {
    let of = |value: Option<&str>| named(|key| value.filter(|_| key == "SSL_CERT_FILE").map(str::to_owned));
    assert_eq!((of(None), of(Some(""))), (None, None));
    assert_eq!(of(Some("/etc/weft/ca.pem")), Some(PathBuf::from("/etc/weft/ca.pem")));
}
