use weft_testkit::TempDir;

use super::*;

fn ports(settings: &str) -> Vec<u16> {
    listened_on(settings).unwrap().into_iter().collect()
}

#[test]
fn reads_the_ports_where_sshd_listens_and_not_the_one_it_only_names() {
    // OpenSSH 9.6 with `ListenAddress 0.0.0.0:2222` and no `Port`: nothing listens on 22.
    assert_eq!(ports("port 22\naddressfamily any\nlistenaddress 0.0.0.0:2222\nusepam yes\n"), [2222]);
    assert_eq!(ports("port 22\nlistenaddress [::]:2222\n"), [2222]);
    assert_eq!(ports("port 22\nport 2222\nlistenaddress [::]:2222\nlistenaddress 0.0.0.0:22\n"), [22, 2222]);
    assert_eq!(ports("listenaddress 10.0.0.1:2200 rdomain blue\n"), [2200]);
}

#[test]
fn reads_no_ports_from_an_answer_that_does_not_name_them_all() {
    for settings in ["", "port 22\n", "listenaddress 0.0.0.0:22\nlistenaddress nowhere\n", "listenaddress \n"]
    {
        listened_on(settings).unwrap_err();
    }
}

#[test]
fn knows_where_sshd_names_no_address_beside_a_wrong_password_through_keyboard_interactive() {
    let all = "usepam yes\nkbdinteractiveauthentication yes\nusedns yes\n";
    assert!(names_no_address(all));
    for setting in ["usepam", "kbdinteractiveauthentication", "usedns"] {
        assert!(
            !names_no_address(&all.replace(&format!("{setting} yes"), &format!("{setting} no"))),
            "{setting}"
        );
        assert!(!names_no_address(&all.replace(&format!("{setting} yes\n"), "")), "{setting} is not said");
    }
}

#[test]
fn makes_sshds_folder_as_the_install_does_and_leaves_one_that_is_there() {
    let dir = TempDir::new("sshd-folder");
    let folder = dir.path().join("run/sshd");
    let mode = || std::fs::metadata(&folder).unwrap().permissions().mode() & 0o7777;
    ensure_folder(&folder).unwrap();
    assert_eq!(mode(), 0o755);
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700)).unwrap();
    ensure_folder(&folder).unwrap();
    assert_eq!(mode(), 0o700);
}
