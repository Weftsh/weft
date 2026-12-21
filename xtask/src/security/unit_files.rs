//! Every service Weft installs may hold as many open files as it needs. systemd gives one 1,024 unless its unit says
//! otherwise, and each connection is a file: a thousand callers that ask nothing would leave the control plane or a
//! router unable to take another, and a build ran out at its default (decision 0204).

use super::{Code, line_of};

pub(super) fn shape(code: &[Code]) -> Vec<String> {
    code.iter().flat_map(|(file, text)| unlimited(file, text)).collect()
}

/// Each `[Service]` in `text` that systemd keeps running and that sets no `LimitNOFILE`. One that runs once and ends,
/// or a drop-in, serves nobody.
fn unlimited(file: &str, text: &str) -> Vec<String> {
    let services = text.match_indices("[Service]").filter(|(at, _)| {
        let section = text.get(at + 1..).unwrap_or_default();
        let section = section.split("\n[").next().unwrap_or_default();
        section.contains("Restart=always") && !section.contains("LimitNOFILE=")
    });
    services
        .map(|(at, _)| {
            format!(
                "{file}:{}: a service with no LimitNOFILE has 1,024 open files, a connection each: set \
                 LimitNOFILE=65536 (decision 0204)",
                line_of(text, at)
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_a_service_kept_running_with_systemds_own_limit_on_open_files() {
        let unit = |limit: &str| {
            format!(
                "cat <<'U'\n[Unit]\nDescription=x\n\n[Service]\nExecStart=/x\nRestart=always\n{limit}\n[Install]\n"
            )
        };
        assert_eq!(unlimited("install/x.sh", &unit("LimitNOFILE=65536\n")), Vec::<String>::new());
        let found = unlimited("install/x.sh", &unit(""));
        assert!(found[0].starts_with("install/x.sh:5: "), "{found:?}");
        // The limit of the next service is not this one's.
        let two = unit("") + &unit("LimitNOFILE=65536\n");
        assert_eq!(unlimited("install/x.sh", &two).len(), 1);
        let once = "[Service]\nType=oneshot\nExecStart=/x\n\n[Install]\n";
        assert_eq!(unlimited("install/x.sh", once), Vec::<String>::new());
    }
}
