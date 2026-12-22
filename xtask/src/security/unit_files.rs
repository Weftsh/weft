//! Every service Weft installs may hold as many open files as it needs. systemd gives one 1,024 unless its unit says
//! otherwise, and each connection is a file: a thousand callers that ask nothing would leave the control plane or a
//! router unable to take another, and a build ran out at its default (decision 0204).

use super::{Code, line_of};

/// The open files each service that stays up may hold.
const OPEN_FILES: u64 = 65_536;

pub(super) fn shape(code: &[Code]) -> Vec<String> {
    code.iter().flat_map(|(file, text)| unlimited(file, text)).collect()
}

/// Each `[Service]` in `text` that systemd starts again when it ends and that does not raise `LimitNOFILE`. One that
/// runs once and ends, or a drop-in, serves nobody.
fn unlimited(file: &str, text: &str) -> Vec<String> {
    let services = text.match_indices("[Service]").filter(|(at, header)| {
        let line = text.get(..*at).unwrap_or_default().rsplit('\n').next().unwrap_or_default();
        let settings = settings(text.get(at + header.len()..).unwrap_or_default());
        !is_comment(line)
            && last(&settings, "Restart").is_some_and(|restart| restart != "no")
            && !last(&settings, "LimitNOFILE").is_some_and(is_enough)
    });
    services
        .map(|(at, _)| {
            format!(
                "{file}:{}: a service whose LimitNOFILE is not {OPEN_FILES} or more runs out of open files, a \
                 connection each (systemd's own limit is 1,024): set LimitNOFILE={OPEN_FILES} (decision 0204)",
                line_of(text, at)
            )
        })
        .collect()
}

/// Whether systemd passes over `line`.
fn is_comment(line: &str) -> bool {
    line.trim_start().starts_with(['#', ';'])
}

/// The settings of the section `text` starts in the middle of, as systemd reads them: none of a comment, none of a line
/// that goes on from one ending in a backslash, and no more once another section starts. A unit may be written in a Rust
/// string with its line ends escaped.
fn settings(text: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut goes_on = false;
    for line in text.lines().flat_map(|line| line.strip_suffix("\\n\\").unwrap_or(line).split("\\n")).skip(1)
    {
        let line = line.trim();
        if is_comment(line) {
            continue;
        }
        if line.starts_with('[') && !goes_on {
            break;
        }
        let setting = line.split_once('=').filter(|_| !goes_on);
        found.extend(setting.map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned())));
        goes_on = line.ends_with('\\');
    }
    found
}

/// What `name` is set to: the last one said, and nothing where that is empty, which takes back the ones before it.
fn last<'s>(settings: &'s [(String, String)], name: &str) -> Option<&'s str> {
    let (_, value) = settings.iter().rev().find(|(set, _)| set == name)?;
    Some(value.as_str()).filter(|value| !value.is_empty())
}

/// A limit, or a soft one and a hard one (`65536:524288`), none under what a service needs.
fn is_enough(limit: &str) -> bool {
    limit
        .split(':')
        .all(|limit| limit == "infinity" || limit.parse().is_ok_and(|limit: u64| limit >= OPEN_FILES))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A unit as an install script writes it, `settings` the lines of its service after the first.
    fn unit(settings: &str) -> String {
        format!(
            "cat <<'U'\n[Unit]\nDescription=x\n\n[Service]\nExecStart=/x\n{settings}\n[Install]\nWantedBy=y\nU\n"
        )
    }

    fn refused(settings: &str) -> bool {
        !unlimited("install/x.sh", &unit(settings)).is_empty()
    }

    #[test]
    fn refuses_a_service_kept_running_with_systemds_own_limit_on_open_files() {
        assert!(!refused("Restart=always\nLimitNOFILE=65536\n"));
        let found = unlimited("install/x.sh", &unit("Restart=always\n"));
        assert!(found[0].starts_with("install/x.sh:5: "), "{found:?}");
        assert!(refused("Restart=on-failure\n"), "started again when it fails, it stays up as well");
        assert!(!refused("Type=oneshot\n"), "one that runs once and ends");
        assert!(!refused("Restart=no\n"));
        // The limit of the next service is not this one's.
        let two = unit("Restart=always\n") + &unit("Restart=always\nLimitNOFILE=65536\n");
        assert_eq!(unlimited("install/x.sh", &two).len(), 1);
    }

    /// systemd passes over a line that starts with `#` or `;`, so a setting there is none.
    #[test]
    fn reads_no_setting_from_a_comment() {
        for comment in ["#", "# ", ";", "  ; ", "# it's 1,024 without \""] {
            assert!(refused(&format!("Restart=always\n{comment}LimitNOFILE=65536\n")), "{comment}");
            assert!(!refused(&format!("{comment}Restart=always\n")), "{comment}: it is not kept running");
        }
        assert!(!refused("Restart=always\n# LimitNOFILE=1024\nLimitNOFILE=65536\n"));
        let unused = "# [Service]\nRestart=always\n";
        assert_eq!(unlimited("install/x.sh", unused), Vec::<String>::new(), "no service at all");
    }

    #[test]
    fn reads_a_setting_as_systemd_does() {
        assert!(!refused("  Restart = always\n  LimitNOFILE = 65536 \n"), "spaces around it say nothing");
        assert!(refused("Restart=always\nMyLimitNOFILE=65536\n"), "another setting's name");
        assert!(refused("Restart=always\nExecStartPost=/x \\\nLimitNOFILE=65536\n"), "still the command");
        assert!(refused("Restart=always\nExecStartPost=/x \\\n# why\nLimitNOFILE=65536\n"), "past a comment");
        assert!(refused("Restart=always\nLimitNOFILE=65536\nLimitNOFILE=\n"), "taken back");
        assert!(refused("Restart=always\nLimitNOFILE=65536\nLimitNOFILE=1024\n"), "the last one said");
        for (limit, enough) in
            [("65536:524288", true), ("infinity", true), ("1024:524288", false), ("{n}", false)]
        {
            assert_eq!(refused(&format!("Restart=always\nLimitNOFILE={limit}\n")), !enough, "{limit}");
        }
    }

    #[test]
    fn reads_a_unit_in_a_rust_string_with_its_line_ends_escaped() {
        let escaped = |limit: &str| {
            format!(
                "let unit = \"[Unit]\\n\\\n         [Service]\\n\\\n         Restart=always\\n{limit}\\n[Install]\";\n"
            )
        };
        assert_eq!(unlimited("bins/x.rs", &escaped("LimitNOFILE=65536")), Vec::<String>::new());
        assert_eq!(unlimited("bins/x.rs", &escaped("# LimitNOFILE=65536")).len(), 1);
    }
}
