//! The processes of a process group, from `/proc`: each process an app's shell started stays in the group it was
//! started in, so its members are the app and everything it started (one that leaves its group on purpose aside).

/// The pids whose process group is `group`; `None` where `/proc` cannot be read (not Linux).
pub(crate) fn members(group: u32) -> Option<Vec<u32>> {
    let entries = std::fs::read_dir("/proc").ok()?;
    let pids = entries.flatten().filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok());
    Some(
        pids.filter(|pid| {
            std::fs::read_to_string(format!("/proc/{pid}/stat")).ok().and_then(|stat| group_of(&stat))
                == Some(group)
        })
        .collect(),
    )
}

/// The process group in a `/proc/<pid>/stat` line: after the name in brackets (which may hold spaces and brackets
/// of its own, so fields are counted from the last `)`), the state, the parent and then the group.
fn group_of(stat: &str) -> Option<u32> {
    let (_, after) = stat.rsplit_once(')')?;
    after.split_whitespace().nth(2)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_group_after_a_name_with_brackets_and_spaces() {
        assert_eq!(group_of("4242 (node (a) b) S 1 4240 4240 0 -1 4194560"), Some(4240));
        assert_eq!(group_of("garbage"), None);
    }
}
