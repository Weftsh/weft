use super::*;

/// A server's `/etc/ssh`: the main file, and each file `Include /etc/ssh/sshd_config.d/*.conf` finds.
fn takes(main: &str, drop_ins: &[HostFile]) -> Option<bool> {
    sshd_takes_passwords(&said(main), &|pattern| {
        assert_eq!(pattern, "/etc/ssh/sshd_config.d/*.conf");
        drop_ins.to_vec()
    })
}

fn said(text: &str) -> HostFile {
    HostFile::Said(text.to_owned())
}

/// What Ubuntu and Debian ship as `/etc/ssh/sshd_config`, less its comments.
const SHIPPED: &str = "\
Include /etc/ssh/sshd_config.d/*.conf
KbdInteractiveAuthentication no
UsePAM yes
X11Forwarding yes
";

#[test]
fn reads_passwords_on_and_off_however_the_line_is_written() {
    assert_eq!(takes("passwordauthentication no\n", &[]), Some(false));
    assert_eq!(takes("PasswordAuthentication yes", &[]), Some(true));
    assert_eq!(takes("PasswordAuthentication=no", &[]), Some(false));
    assert_eq!(takes("  PasswordAuthentication = \"no\"  # by key", &[]), Some(false));
}

#[test]
fn sshd_with_nothing_set_allows_passwords() {
    assert_eq!(takes("# PasswordAuthentication no\nPermitRootLogin no\n", &[]), Some(true));
    assert_eq!(takes("passwordauthenticationno", &[]), Some(true), "not that keyword");
    assert_eq!(takes(SHIPPED, &[]), Some(true));
}

#[test]
fn the_first_value_counts_and_a_drop_in_comes_where_its_include_stands() {
    let (no, yes) = (said("PasswordAuthentication no\n"), said("PasswordAuthentication yes\n"));
    assert_eq!(takes(SHIPPED, &[no.clone(), yes.clone()]), Some(false));
    assert_eq!(takes(SHIPPED, &[yes, no.clone()]), Some(true));
    assert_eq!(takes(&format!("PasswordAuthentication yes\n{SHIPPED}"), &[no]), Some(true));
}

#[test]
fn a_drop_in_the_main_file_does_not_include_is_not_read() {
    let main = "KbdInteractiveAuthentication no\nPasswordAuthentication yes\n";
    assert_eq!(takes(main, &[said("PasswordAuthentication no\n")]), Some(true));
}

#[test]
fn a_file_it_cannot_read_leaves_what_it_could_have_said_unknown() {
    let no = said("PasswordAuthentication no\nKbdInteractiveAuthentication no\n");
    // cloud-init's own drop-in is root's alone, and comes before the cloud image's.
    assert_eq!(takes(SHIPPED, &[HostFile::Unreadable, no.clone()]), None);
    assert_eq!(sshd_takes_passwords(&HostFile::Unreadable, &|_| Vec::new()), None);
    // Weft's own comes first, and nothing after it changes what it decided.
    assert_eq!(takes(SHIPPED, &[no, HostFile::Unreadable]), Some(false));
    assert_eq!(takes(SHIPPED, &[said("PasswordAuthentication yes\n"), HostFile::Unreadable]), Some(true));
    // What was not read could have come first and allowed a password alone.
    assert_eq!(takes(SHIPPED, &[HostFile::Unreadable, said("AuthenticationMethods publickey\n")]), None);
}

#[test]
fn a_server_with_no_sshd_config_is_not_judged() {
    assert_eq!(sshd_takes_passwords(&HostFile::Absent, &|_| Vec::new()), None);
}

#[test]
fn passwords_allowed_in_a_match_block_are_not_reported_off() {
    let text = "PasswordAuthentication no\nMatch User anon\nPasswordAuthentication yes\n";
    assert_eq!(takes(text, &[]), Some(true));
    // What a block turns off for some is still on for everyone else.
    let text = "KbdInteractiveAuthentication no\nMatch Address 10.0.0.0/8\n  PasswordAuthentication no\n";
    assert_eq!(takes(text, &[]), Some(true));
}

#[test]
fn a_match_block_ends_with_the_file_it_is_in() {
    let sftp = said("Match Group sftp\nForceCommand internal-sftp\n");
    let main = format!("{SHIPPED}PasswordAuthentication no\n");
    assert_eq!(takes(&main, &[sftp]), Some(false), "the main file's own line is outside it");
}

#[test]
fn a_password_asked_for_through_pam_is_a_password() {
    let main = "PasswordAuthentication no\nUsePAM yes\n";
    assert_eq!(takes(main, &[]), Some(true), "keyboard-interactive is on unless turned off");
    assert_eq!(takes(&format!("{main}KbdInteractiveAuthentication no\n"), &[]), Some(false));
    assert_eq!(takes("PasswordAuthentication no\n", &[]), Some(false), "with no PAM there is nothing to ask");
}

#[test]
fn a_second_factor_asked_for_after_a_key_is_not_a_password_alone() {
    let main =
        "PasswordAuthentication no\nUsePAM yes\nAuthenticationMethods publickey,keyboard-interactive\n";
    assert_eq!(takes(main, &[]), Some(false));
    let either = "UsePAM yes\nAuthenticationMethods publickey keyboard-interactive\n";
    assert_eq!(takes(either, &[]), Some(true));
}

#[test]
fn a_file_that_includes_itself_ends() {
    let again = || said("Include /etc/ssh/sshd_config.d/*.conf\n");
    let judged = sshd_takes_passwords(&again(), &|_| vec![again()]);
    assert_eq!(judged, None);
}
