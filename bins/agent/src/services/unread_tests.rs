//! What this agent cannot know of a service is never taken for the harmless case: a password that does not open, a file
//! that cannot be read, a fetch that could not begin.

use super::*;

const NO_PASSWORD: &str = "its password no longer opens";

impl Service {
    fn is_told(&self, more: &serde_json::Value) {
        tell(&self.agent, &json!([told(DB, more)]));
    }

    /// As the control plane tells it: none of its variables is known.
    fn password_no_longer_opens(&self) {
        self.is_told(&json!({ "variables": {}, "cannot_start": NO_PASSWORD }));
    }

    fn given_up_file(&self) -> std::path::PathBuf {
        self.server.data.path().join("services/svc_1/given-up")
    }
}

#[test]
fn nothing_one_printed_is_said_logged_or_written_while_its_password_does_not_open() {
    for has_listened in [true, false] {
        // The runtime's last line is one the service did not print, or did.
        for own in ["", &format!("\nkilled with {PASSWORD}\n")] {
            let mut service = Service::new("service-unread-password");
            if !has_listened {
                service.server.runtime.all_listen_but(&[DB]);
            }
            service.looks(3);
            service.password_no_longer_opens();
            service.server.runtime.print(DB, &format!("bad password {PASSWORD}\n"));
            let ((), lines) = traced(|| {
                service.looks(1);
                service.ends(&format!("bad password {PASSWORD}\n{own}"));
                service.looks(2);
            });
            let said = service.says();
            let (ServiceState::Stopped { why } | ServiceState::Failed { why }) = &said else {
                panic!("{said:?}")
            };
            assert_eq!(matches!(said, ServiceState::Failed { .. }), !has_listened, "{said:?}");
            assert!(why.starts_with(NO_PASSWORD) && why.contains("it exited with code 1"), "{why}");
            let written = std::fs::read_to_string(service.given_up_file()).unwrap_or_default();
            assert_eq!(written.is_empty(), has_listened);
            assert!(!lines.is_empty());
            for told in [why.as_str(), &written, &format!("{lines:?}")] {
                assert!(!told.contains(PASSWORD) && !told.contains("bad password"), "{told}");
            }
        }
    }
}

/// What the runtime said was heard while the password was known, and is said again when it is not.
#[test]
fn what_was_said_of_one_before_its_password_no_longer_opened_is_redacted_after_it_too() {
    let mut service = Service::up("service-unread-later");
    service.server.runtime.exit(DB, Some(1), "");
    service.server.runtime.cannot_run_services(&format!("no env POSTGRES_PASSWORD={PASSWORD}"));
    service.looks(2);
    service.password_no_longer_opens();
    let ((), lines) = traced(|| service.looks(1));
    let ServiceState::Stopped { why } = service.says() else { panic!("{:?}", service.says()) };
    assert!(why.contains("no env POSTGRES_PASSWORD=[redacted]"), "{why}");
    assert!(!format!("{lines:?}").contains(PASSWORD), "{lines:?}");
}

/// A folder in the file's place, which is there and cannot be read.
#[test]
fn one_that_may_have_been_given_up_is_not_started_until_that_can_be_read() {
    let mut service = Service::new("service-unread-given-up");
    std::fs::create_dir_all(service.given_up_file()).unwrap();
    service.next_agent();
    let ((), lines) = traced(|| {
        for _ in 0..700 {
            service.looks(1);
            let ServiceState::Starting { why: Some(why), .. } = service.says() else {
                panic!("{:?}", service.says())
            };
            assert!(why.starts_with("cannot read whether the service was given up: "), "{why}");
        }
    });
    assert_eq!(lines.len(), 1, "it is logged once: {lines:?}");
    let folder = service.given_up_file().parent().unwrap().to_owned();
    assert_eq!(std::fs::read_dir(folder).unwrap().count(), 1, "nothing is written");
    assert_eq!(service.server.made(), 0);

    std::fs::remove_dir(service.given_up_file()).unwrap();
    std::fs::write(service.given_up_file(), "it never listened").unwrap();
    service.looks(1);
    assert_eq!((service.failed(), service.server.made()), ("it never listened".to_owned(), 0));
}

#[test]
fn one_that_was_not_given_up_after_all_or_has_listened_is_run() {
    for has_listened in [true, false] {
        let mut service = Service::new("service-unread-runs");
        std::fs::create_dir_all(service.given_up_file()).unwrap();
        if has_listened {
            service.running.folder.note_listened().unwrap();
        }
        service.next_agent();
        service.looks(3);
        assert_eq!(service.server.made(), usize::from(has_listened));
        if !has_listened {
            std::fs::remove_dir(service.given_up_file()).unwrap();
            service.looks(3);
        }
        assert!(matches!(service.says(), ServiceState::Running { .. }), "{:?}", service.says());
        assert_eq!(service.server.made(), 1);
    }
}

#[test]
fn with_no_image_builder_a_fetch_is_tried_once_a_minute_and_ten_times() {
    let mut service = Service::new("service-unread-builder");
    service.running.images = None;
    let ((), lines) = traced(|| {
        for _ in 0..599 {
            service.looks(1);
            let ServiceState::Starting { step: StartStep::FetchingImage, why: Some(why) } = service.says()
            else {
                panic!("at {}: {:?}", service.at, service.says())
            };
            assert!(why.contains("fetched with buildah, which this server lacks"), "{why}");
        }
    });
    // Each try says that it fetches, and then why not: a line of its own.
    assert_eq!(lines.len(), 10, "{lines:?}");
    service.looks(100);
    assert!(service.failed().contains("which this server lacks"));
}
