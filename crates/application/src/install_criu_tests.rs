//! Where the install takes CRIU from (decision 0168): the system's archive, or on Ubuntu 24.04, whose archive has none,
//! CRIU's own PPA, held to CRIU alone; and an install that goes on without CRIU when neither has it.

use std::os::unix::fs::PermissionsExt;
use std::process::Command;

use weft_testkit::TempDir;

use super::CRIU;

/// The PPA's signing key, as Launchpad names it for `~criu/+archive/ubuntu/ppa`.
const PPA_KEY_FINGERPRINT: &str = "4E2A48715C45AEEC077B48169B29EEC9246B6CE2";

/// What `criu_package` chose, and what it left in the apt folder, with an `apt-cache` that has CRIU in the archive
/// (`in_archive`) or only once the PPA's indexes are in, and an `apt-get update` that `answers` or does not.
struct Chosen {
    package: String,
    said: String,
    updates: Vec<String>,
    apt: TempDir,
}

impl Chosen {
    fn has(&self, file: &str) -> bool {
        self.apt.path().join(file).exists()
    }

    fn read(&self, file: &str) -> String {
        std::fs::read_to_string(self.apt.path().join(file)).unwrap()
    }
}

fn choose(system: &str, in_archive: bool, answers: bool) -> Chosen {
    let programs = TempDir::new("install-criu-programs");
    let apt = TempDir::new("install-criu-apt");
    let stand_ins = [
        (
            "apt-cache",
            "#!/bin/sh\n[ \"$1 $2\" = 'policy criu' ] || exit 2\necho 'criu:'\n\
             if [ \"$IN_ARCHIVE\" = yes ] || [ -e \"$NOTES/ppa-indexes\" ]; then\n\
             echo '  Candidate: 4.3-1ppa2.24.04'; else echo '  Candidate: (none)'; fi\n",
        ),
        (
            "apt-get",
            "#!/bin/sh\necho \"$*\" >> \"$NOTES/updates\"\n[ \"$ANSWERS\" = yes ] || exit 100\n\
             touch \"$NOTES/ppa-indexes\"\n",
        ),
    ];
    for (name, body) in stand_ins {
        let path = programs.path().join(name);
        std::fs::write(&path, body).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = format!("{}:{}", programs.path().display(), std::env::var("PATH").unwrap_or_default());
    let out = Command::new("bash")
        .env("LC_ALL", "C")
        .arg("-c")
        .arg(format!("set -euo pipefail\n{CRIU}\ncriu_package \"$1\" \"$2\""))
        .args(["criu", &apt.path().display().to_string(), system])
        .env("PATH", path)
        .env("NOTES", programs.path())
        .env("IN_ARCHIVE", if in_archive { "yes" } else { "no" })
        .env("ANSWERS", if answers { "yes" } else { "no" })
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let updates = std::fs::read_to_string(programs.path().join("updates")).unwrap_or_default();
    Chosen {
        package: String::from_utf8_lossy(&out.stdout).trim().to_owned(),
        said: String::from_utf8_lossy(&out.stderr).into_owned(),
        updates: updates.lines().map(str::to_owned).collect(),
        apt,
    }
}

const PPA_FILES: [&str; 3] =
    ["keyrings/weft-criu.asc", "sources.list.d/weft-criu.sources", "preferences.d/weft-criu"];

#[test]
fn takes_criu_from_the_systems_own_archive_where_it_has_it() {
    for system in ["ubuntu:resolute", "debian:trixie", "ubuntu:noble"] {
        let chosen = choose(system, true, true);
        assert_eq!(chosen.package, "criu", "{system}");
        assert!(chosen.updates.is_empty(), "no other source is added on {system}: {:?}", chosen.updates);
        assert!(PPA_FILES.iter().all(|file| !chosen.has(file)), "{system}");
        assert_eq!(chosen.said, "");
    }
}

#[test]
fn takes_criu_from_its_own_ppa_on_ubuntu_24_04_whose_archive_has_none() {
    let chosen = choose("ubuntu:noble", false, true);
    assert_eq!(chosen.package, "criu", "{}", chosen.said);
    let apt = chosen.apt.path().display().to_string();
    assert_eq!(
        chosen.updates,
        [format!(
            "update -qq -o Dir::Etc::SourceList={apt}/sources.list.d/weft-criu.sources -o Dir::Etc::SourceParts=/dev/null \
             -o APT::Get::List-Cleanup=0"
        )],
        "the PPA's indexes alone, once, keeping the archive's"
    );
    assert_eq!(
        chosen.read("sources.list.d/weft-criu.sources"),
        format!(
            "# Weft's (decision 0168): CRIU, which Ubuntu 24.04's archive does not carry, from CRIU's own PPA.\n\
             Types: deb\nURIs: http://ppa.launchpadcontent.net/criu/ppa/ubuntu\nSuites: noble\nComponents: main\n\
             Signed-By: {apt}/keyrings/weft-criu.asc\n"
        ),
        "checked against its own key, and no other"
    );
    assert_eq!(
        chosen.read("preferences.d/weft-criu"),
        "# Weft's (decision 0168): nothing from CRIU's PPA but CRIU itself.\nPackage: *\nPin: release o=LP-PPA-criu\n\
         Pin-Priority: -1\n\nPackage: criu libcompel1\nPin: release o=LP-PPA-criu\nPin-Priority: 500\n",
        "apt takes nothing else from it, whatever the PPA comes to carry"
    );
    assert_eq!(chosen.said, "");
}

#[test]
fn goes_on_without_criu_and_takes_the_ppa_away_when_it_does_not_answer() {
    let chosen = choose("ubuntu:noble", false, false);
    assert_eq!(chosen.package, "");
    assert_eq!(chosen.updates.len(), 1, "tried once: {:?}", chosen.updates);
    assert!(
        PPA_FILES.iter().all(|file| !chosen.has(file)),
        "no source left that the server's own updates trip on"
    );
    assert!(
        chosen.said.contains("CRIU's PPA did not answer: frozen apps will be started afresh"),
        "{}",
        chosen.said
    );
}

#[test]
fn goes_on_without_criu_where_neither_the_archive_nor_the_ppa_has_it() {
    for system in ["debian:bookworm", "ubuntu:jammy", ":"] {
        let chosen = choose(system, false, true);
        assert_eq!(chosen.package, "", "{system}");
        assert!(chosen.updates.is_empty(), "the PPA is for 24.04 alone, not {system}");
        assert!(PPA_FILES.iter().all(|file| !chosen.has(file)), "{system}");
        assert!(
            chosen.said.contains("CRIU is not in this system's archive: frozen apps will be started afresh"),
            "{}",
            chosen.said
        );
    }
}

/// The key written is the one Launchpad names for the PPA, so apt trusts the PPA's indexes and nothing signed by any
/// other key.
#[test]
fn writes_the_ppas_own_key_by_its_fingerprint() {
    let chosen = choose("ubuntu:noble", false, true);
    let home = TempDir::new("install-criu-gnupg");
    std::fs::set_permissions(home.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let key = chosen.apt.path().join("keyrings/weft-criu.asc");
    let out = Command::new("gpg")
        .args(["--batch", "--with-colons", "--show-keys"])
        .arg(&key)
        .env("GNUPGHOME", home.path())
        .output()
        .expect("gpg, which reads the key as apt does");
    let shown = String::from_utf8_lossy(&out.stdout);
    let fingerprints: Vec<&str> = shown
        .lines()
        .filter(|line| line.starts_with("fpr:"))
        .filter_map(|line| line.split(':').nth(9))
        .collect();
    assert_eq!(fingerprints, [PPA_KEY_FINGERPRINT], "one key, the PPA's: {shown}");
    assert!(shown.contains("Launchpad PPA for criu"), "{shown}");
}

#[test]
fn the_install_asks_for_criu_with_the_servers_apt_folder_and_system_before_installing() {
    let server = weft_domain::ServerId::parse("srv_abc").unwrap();
    let settings = crate::InstallSettings {
        server: &server,
        control_plane: "https://cp.example.com",
        agent_token: "a-token-of-at-least-thirty-two-chars",
        releases: "https://github.com/weftsh/weft/releases/download",
        version: "0.1.0",
        release_key: None,
        locked_down: false,
    };
    let script = crate::install_script(&settings).unwrap();
    let at = |needle: &str| script.find(needle).unwrap_or_else(|| panic!("no {needle:?} in the script"));
    assert!(script.contains(CRIU), "the functions are in the script as they are tested");
    let asked = at("criu=\"$(criu_package /etc/apt \"$(. /etc/os-release 2>/dev/null; \
                    echo \"${ID:-}:${VERSION_CODENAME:-}\")\")\"\n");
    assert!(at("archive_indexes\n") < asked, "once the archive's indexes are in");
    assert!(asked < at("archive_packages ca-certificates"), "before the one install, which takes $criu");
}
