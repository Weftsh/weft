use super::*;

fn said(text: &str) -> HostFile {
    HostFile::Said(text.to_owned())
}

#[test]
fn reads_only_the_names_apt_reads() {
    for name in ["20auto-upgrades", "52weft-upgrades", "50unattended-upgrades", "99local.conf", "my_own"] {
        assert!(apt_reads(name), "{name}");
    }
    for name in [
        "20auto-upgrades.ucf-dist",
        "20auto-upgrades.dpkg-old",
        "20auto-upgrades.bak",
        "20auto-upgrades~",
        ".20auto-upgrades",
        "README.txt",
        "#20auto-upgrades#",
    ] {
        assert!(!apt_reads(name), "{name}");
    }
}

#[test]
fn the_last_value_counts() {
    let off = said("APT::Periodic::Unattended-Upgrade \"0\";\n");
    let on = said("// later Weft drop-in\nAPT::Periodic::Unattended-Upgrade \"1\";\n");
    assert_eq!(apt_upgrades_itself(&[off.clone(), on.clone()]), UnattendedStanding::Active);
    assert_eq!(apt_upgrades_itself(&[on, off]), UnattendedStanding::Inactive);
}

#[test]
fn periodic_enable_zero_is_inactive() {
    let on = said("APT::Periodic::Unattended-Upgrade \"1\";\n");
    assert_eq!(
        apt_upgrades_itself(&[on.clone(), said("APT::Periodic::Enable \"0\";\n")]),
        UnattendedStanding::Inactive
    );
    assert_eq!(
        apt_upgrades_itself(&[on, said("APT::Periodic::Enable \"1\";\n")]),
        UnattendedStanding::Active
    );
}

#[test]
fn nothing_set_is_inactive_since_apts_own_default_is_never() {
    assert_eq!(apt_upgrades_itself(&[said("// nothing\n")]), UnattendedStanding::Inactive);
    assert_eq!(apt_upgrades_itself(&[]), UnattendedStanding::Inactive);
}

#[test]
fn a_file_it_cannot_read_leaves_the_answer_unknown() {
    let on = said("APT::Periodic::Unattended-Upgrade \"1\";\n");
    assert_eq!(apt_upgrades_itself(&[on.clone(), HostFile::Unreadable]), UnattendedStanding::Unknown);
    assert_eq!(apt_upgrades_itself(&[on, HostFile::Absent]), UnattendedStanding::Active);
}

#[test]
fn reads_settings_however_apt_lets_them_be_written() {
    for (text, standing) in [
        ("APT { Periodic { Unattended-Upgrade \"1\"; }; };", UnattendedStanding::Active),
        (
            "APT::Periodic {\n  Unattended-Upgrade \"1\"; // daily\n  Enable \"0\";\n};",
            UnattendedStanding::Inactive,
        ),
        ("apt::periodic::unattended-upgrade 7d;", UnattendedStanding::Active),
        ("APT::Periodic::Unattended-Upgrade \"always\";", UnattendedStanding::Active),
        ("/* APT::Periodic::Unattended-Upgrade \"1\"; */", UnattendedStanding::Inactive),
        ("# APT::Periodic::Unattended-Upgrade \"1\";", UnattendedStanding::Inactive),
        ("#clear APT::Periodic;\n", UnattendedStanding::Inactive),
        ("#include \"/etc/other\";\n", UnattendedStanding::Unknown),
        ("APT::Periodic::Unattended-Upgrade \"often\";", UnattendedStanding::Unknown),
        (
            "Acquire::http::Proxy \"http://proxy:3128//\";\nAPT::Periodic::Unattended-Upgrade \"1\";",
            UnattendedStanding::Active,
        ),
        (
            "DPkg::Post-Invoke {\"if [ -d /var ]; then true; fi\";};\nAPT::Periodic::Unattended-Upgrade \"1\";",
            UnattendedStanding::Active,
        ),
        ("APT::Periodic::Unattended-Upgrade \"1", UnattendedStanding::Inactive),
    ] {
        assert_eq!(apt_upgrades_itself(&[said(text)]), standing, "{text}");
    }
    let cleared = [said("APT::Periodic::Unattended-Upgrade \"1\";"), said("#clear APT::Periodic;")];
    assert_eq!(apt_upgrades_itself(&cleared), UnattendedStanding::Inactive);
}
