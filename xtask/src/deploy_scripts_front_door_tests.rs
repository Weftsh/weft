//! The front door's two files on weft-sh (decision 0269): tested by nginx before it takes them, put back with the rest, and
//! never a word of nginx's own in the deploy's log, which anyone can read.

use std::os::unix::fs::PermissionsExt;
use std::process::Output;

use super::sandbox::{HealthServer, Sandbox, write_executable};

const FILES: [&str; 2] = ["https-names.map", "http-names.conf"];
const OLD: [&str; 2] = ["old-map\n", "old-conf\n"];
const NEW: [&str; 2] = ["new-map\n", "new-conf\n"];
/// A name of the server's that is nobody's business. nginx and systemctl say it on both outputs, whatever they are asked.
const PRIVATE: &str = "made-up-private.example";
const UNUSED: &str = "::warning::the front door does not use";

/// A server whose front door has the `installed` files, and a deploy that holds the new ones.
struct Door {
    server: Sandbox,
}

impl Door {
    fn new(label: &str, installed: Option<[&str; 2]>) -> Self {
        let server = Sandbox::with_caddy(label);
        for (file, new) in FILES.iter().zip(NEW) {
            server.pack(&format!("nginx/{file}"), new);
        }
        let door = Self { server };
        if let Some(texts) = installed {
            std::fs::create_dir_all(&door.server.front_door).expect("mkdir");
            for (file, text) in FILES.iter().zip(texts) {
                std::fs::write(door.server.front_door.join(file), text).expect("an installed file");
            }
        }
        door
    }

    /// nginx includes the first `included` of the files, and does what `more` says before it answers.
    fn nginx(self, included: usize, more: &str) -> Self {
        let mut answer = String::new();
        for file in FILES.iter().take(included) {
            let path = self.server.front_door.join(file);
            answer.push_str(&format!("echo '# configuration file {}:'\n", path.display()));
        }
        self.stand_in("nginx", &format!("{more}\nif [ \"$1\" = -T ]; then\n:\n{answer}fi"));
        self
    }

    /// systemctl does what `more` says.
    fn systemctl(self, more: &str) -> Self {
        self.stand_in("systemctl", more);
        self
    }

    /// Both stand-ins write what they are asked in one log, and with it which map was there when they were.
    fn stand_in(&self, name: &str, does: &str) {
        let (log, map) = (self.server.systemctl_log.display(), self.server.front_door.join(FILES[0]));
        let script = format!(
            "#!/bin/sh\necho \"{name} $* $(cat '{}' 2>/dev/null)\" >> '{log}'\n\
             case \"$*\" in -*|*nginx) echo '{PRIVATE}'; echo '{PRIVATE}' >&2 ;; esac\n{does}\nexit 0\n",
            map.display()
        );
        write_executable(&self.server.shim_bin.join(name), &script);
    }

    /// Deploys, to a control plane that comes up `healthy` or does not, and holds the log to what may be read in public.
    fn deploy(&self, healthy: bool) -> (Output, String) {
        let health = HealthServer::start(if healthy { "200 OK" } else { "500 Internal Server Error" });
        let out = self.server.run_install(&health.url, "f0f0f0f0");
        let said = self.is_quiet(&out);
        (out, said)
    }

    /// What `deploy.yml` runs after a live check that failed.
    fn put_back(&self) -> (Output, String) {
        let out =
            self.server.bash(&self.server.keep.join("front-door.sh")).arg("back").output().expect("bash");
        let said = self.is_quiet(&out);
        (out, said)
    }

    fn is_quiet(&self, out: &Output) -> String {
        let said =
            format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(!said.contains(PRIVATE), "nginx's own words are in the public log: {said}");
        let asked = std::fs::read_to_string(&self.server.systemctl_log).unwrap_or_default();
        if !asked.contains("nginx -") {
            return said;
        }
        let kept = std::fs::metadata(&self.server.nginx_log).expect("a file for what nginx says");
        assert_eq!(kept.permissions().mode() & 0o777, 0o600, "only root reads what nginx says");
        assert!(said.contains(&self.server.nginx_log.display().to_string()), "where it is: {said}");
        let kept = std::fs::read_to_string(&self.server.nginx_log).expect("what nginx said");
        assert_eq!(kept.matches(PRIVATE).count() % 2, 0, "both outputs are kept: {kept}");
        assert!(kept.contains(PRIVATE), "{kept}");
        said
    }

    fn files(&self) -> [Option<String>; 2] {
        FILES.map(|file| std::fs::read_to_string(self.server.front_door.join(file)).ok())
    }

    /// What nginx and systemctl were asked, in order, each with the map that was there.
    fn asked(&self) -> Vec<String> {
        let log = std::fs::read_to_string(&self.server.systemctl_log).unwrap_or_default();
        let _ = std::fs::remove_file(&self.server.systemctl_log);
        log.lines()
            .filter(|line| !line.starts_with("systemctl show"))
            .map(|line| line.trim().to_owned())
            .collect()
    }

    /// Nothing but the front door was touched.
    fn stopped_first(&self, out: &Output) {
        assert!(!out.status.success(), "a deploy whose front door was not taken is no deploy");
        let read = |path: &std::path::Path| std::fs::read_to_string(path).expect("a live file");
        assert_eq!(read(&self.server.bin), "#!/bin/sh\necho old-bin\n");
        assert_eq!(read(&self.server.site.join("index.html")), "old-site");
        assert_eq!(read(&self.server.dash.join("index.html")), "old-dash");
        assert_eq!(read(&self.server.caddyfile), "old-caddy\n");
        assert_eq!(read(&self.server.record), "20200101T000000Z oldcommit\n");
    }
}

fn some(texts: [&str; 2]) -> [Option<String>; 2] {
    texts.map(|text| Some(text.to_owned()))
}

#[test]
fn files_nginx_does_not_include_yet_are_laid_down_with_one_warning() {
    let not_there = Door::new("door-no-nginx", None).systemctl("");
    for (door, asked) in [
        (not_there, vec![]),
        (Door::new("door-none", None).nginx(0, "").systemctl(""), vec!["nginx -T"]),
        (Door::new("door-one", Some(OLD)).nginx(1, "").systemctl(""), vec!["nginx -T old-map"]),
        (Door::new("door-same", Some(NEW)).nginx(0, "").systemctl(""), vec!["nginx -T new-map"]),
    ] {
        let (out, said) = door.deploy(true);
        assert!(out.status.success(), "{said}");
        assert_eq!(door.files(), some(NEW));
        assert_eq!(said.matches(UNUSED).count(), 1, "{said}");
        for file in FILES {
            let mode =
                std::fs::metadata(door.server.front_door.join(file)).expect("a file").permissions().mode();
            assert_eq!(mode & 0o777, 0o644);
        }
        let of_nginx: Vec<String> = door.asked().into_iter().filter(|line| line.contains("nginx")).collect();
        assert_eq!(of_nginx, asked, "nothing is tested or reloaded");
    }
}

#[test]
fn files_that_are_the_same_are_neither_tested_nor_reloaded() {
    let door = Door::new("door-unchanged", Some(NEW)).nginx(2, "").systemctl("");
    let (out, said) = door.deploy(true);
    assert!(out.status.success() && !said.contains(UNUSED), "{said}");
    assert_eq!(
        door.asked(),
        [
            "nginx -T new-map",
            "systemctl reload caddy new-map",
            "systemctl restart weft-control-plane new-map",
            "systemctl is-active --quiet weft-control-plane new-map"
        ]
    );
}

/// Caddy gets a new name's certificate through the front door, so nginx passes the name on first.
#[test]
fn a_changed_file_is_tested_then_taken_and_only_then_is_caddy_told() {
    for installed in [OLD, [OLD[0], NEW[1]]] {
        let door = Door::new("door-changed", Some(installed)).nginx(2, "").systemctl("");
        let (out, said) = door.deploy(true);
        assert!(out.status.success() && !said.contains(UNUSED), "{said}");
        assert_eq!(door.files(), some(NEW));
        assert_eq!(
            door.asked()[..4],
            [
                "nginx -T old-map",
                "nginx -t new-map",
                "systemctl reload nginx new-map",
                "systemctl reload caddy new-map"
            ]
        );
    }
}

#[test]
fn files_nginx_refuses_stop_the_deploy_before_anything_else() {
    let door = Door::new("door-refused", Some(OLD)).nginx(2, "[ \"$1\" != -t ] || exit 1").systemctl("");
    let (out, said) = door.deploy(true);
    door.stopped_first(&out);
    assert!(said.contains("nginx refused"), "{said}");
    assert_eq!(door.files(), some(OLD));
    assert_eq!(door.asked(), ["nginx -T old-map", "nginx -t new-map"], "never reloaded");
}

#[test]
fn a_reload_that_fails_is_a_refusal_and_the_old_files_are_loaded_again() {
    let door = Door::new("door-reload", Some(OLD)).nginx(2, "").systemctl("[ \"$2\" != nginx ] || exit 1");
    let (out, said) = door.deploy(true);
    door.stopped_first(&out);
    assert!(said.contains("nginx refused"), "{said}");
    assert_eq!(door.files(), some(OLD));
    assert_eq!(
        door.asked(),
        [
            "nginx -T old-map",
            "nginx -t new-map",
            "systemctl reload nginx new-map",
            "systemctl reload nginx old-map"
        ]
    );
}

/// nginx is there and does not say what it includes, as when its configuration is broken: whether it would take the files
/// cannot be known, so only a deploy that changes none goes on.
#[test]
fn nginx_that_cannot_say_what_it_includes_gets_no_changed_file() {
    let broken = |label: &str, installed| Door::new(label, installed).nginx(2, "exit 1").systemctl("");
    for installed in [Some(OLD), Some([NEW[0], OLD[1]]), None] {
        let door = broken("door-broken", installed);
        let (out, said) = door.deploy(true);
        door.stopped_first(&out);
        assert!(said.contains("nginx cannot say what it includes"), "{said}");
        assert_eq!(door.files(), installed.map_or([None, None], some));
        assert_eq!(door.asked().len(), 1, "asked once, and nothing after it");
    }
    let door = broken("door-broken-same", Some(NEW));
    let (out, said) = door.deploy(true);
    assert!(out.status.success(), "{said}");
    assert!(!door.asked().iter().any(|line| line.contains("reload nginx") || line.contains("nginx -t")));
}

#[test]
fn a_deploy_put_back_puts_the_front_door_back() {
    // By install.sh, when the control plane does not come up.
    let door = Door::new("door-back", Some(OLD)).nginx(2, "").systemctl("");
    let (out, said) = door.deploy(false);
    assert!(!out.status.success(), "{said}");
    assert_eq!(door.files(), some(OLD));
    let asked = door.asked();
    let back = |what: &str| asked.iter().rposition(|line| line == what);
    assert!(back("systemctl reload nginx old-map").is_some(), "{asked:?}");
    assert!(back("nginx -T old-map") < back("systemctl reload nginx old-map"), "tested first: {asked:?}");

    // By deploy.yml, when the live check fails; asked twice, the second time changes nothing.
    let door = Door::new("door-back-live", Some(OLD)).nginx(2, "").systemctl("");
    assert!(door.deploy(true).0.status.success());
    door.asked();
    assert!(door.put_back().0.status.success());
    assert_eq!(door.files(), some(OLD));
    assert_eq!(door.asked(), ["nginx -T old-map", "systemctl reload nginx old-map"]);
    assert!(door.put_back().0.status.success());
    assert_eq!(door.asked(), Vec::<String>::new());
}

#[test]
fn putting_back_what_nginx_does_not_use_or_what_did_not_change_reloads_nothing() {
    for (installed, included) in [(OLD, 0), (NEW, 2)] {
        let door = Door::new("door-back-still", Some(installed)).nginx(included, "").systemctl("");
        let (out, said) = door.deploy(false);
        assert!(!out.status.success(), "{said}");
        assert_eq!(door.files(), some(installed));
        assert!(!door.asked().iter().any(|line| line.contains("reload nginx")));
    }
}

/// A file that was not there is taken away, but never from under an nginx that includes it, or that may: it would not start
/// again. The maintainer may have added the line since the files were laid down.
#[test]
fn a_file_that_was_not_there_is_taken_away_unless_nginx_includes_it() {
    let map_alone = [Some(NEW[0].to_owned()), None];
    for (included, more, left) in
        [(0, "", [None, None]), (1, "", map_alone), (2, "", some(NEW)), (2, "exit 1", some(NEW))]
    {
        let door = Door::new("door-new", None).nginx(0, "").systemctl("");
        assert!(door.deploy(true).0.status.success());
        let door = door.nginx(included, more);
        door.asked();
        let (_, said) = door.put_back();
        assert_eq!(door.files(), left, "{said}");
        assert!(!door.asked().iter().any(|line| line.contains("reload nginx")));
    }
    let door = Door::new("door-new-no-nginx", None).systemctl("");
    assert!(!door.deploy(false).0.status.success());
    assert_eq!(door.files(), [None, None]);
}

/// Without its Caddyfile a new name has no site: the front door does not go on passing it.
#[test]
fn a_caddyfile_that_is_not_taken_puts_the_front_door_back_too() {
    let door = Door::new("door-caddy", Some(OLD)).nginx(2, "").systemctl("[ \"$2\" != caddy ] || exit 1");
    let (out, _) = door.deploy(true);
    door.stopped_first(&out);
    assert_eq!(door.files(), some(OLD));
    assert_eq!(door.asked().last().map(String::as_str), Some("systemctl reload nginx old-map"));
}

/// A commit from before the front door's files were deployed leaves them alone, and so does putting it back.
#[test]
fn a_deploy_without_the_files_leaves_the_front_door_alone() {
    let server = Sandbox::with_caddy("door-absent");
    let door = Door { server }.nginx(2, "").systemctl("");
    let (out, said) = door.deploy(true);
    assert!(out.status.success() && !said.contains(UNUSED), "{said}");
    assert_eq!(door.files(), [None, None]);
    assert!(!door.server.keep.join("front-door.sh").exists());
    assert!(!door.asked().iter().any(|line| line.contains("nginx")));
}
