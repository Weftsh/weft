//! The machine gives a process id again, so an agent that was killed may have left folders under this one's names.

use weft_testkit::TempDir;

use super::*;

/// More than this program's other tests take, should they run in this process too.
const LEFT: u32 = 200;

/// Folders under the names this process would take first, each with a file in it.
fn leave(folder: &Path, name: &str) {
    for n in 0..LEFT {
        let left = folder.join(format!("{name}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&left).unwrap();
        std::fs::write(left.join("left"), "left").unwrap();
    }
}

#[test]
fn unpacks_into_an_empty_folder_whatever_a_killed_agent_left() {
    let root = TempDir::new("toolchains-staging");
    let kept = Kept::new(root.path().to_owned());
    let version = Version::new(22, 11, 0);
    leave(&root.path().join("node"), ".staging-22.11.0");
    let staged = kept.staging("node", version).unwrap();
    assert_eq!(std::fs::read_dir(&staged).unwrap().count(), 0, "{}", staged.display());
    let placed = kept.place(&staged, "node", version, None).unwrap();
    assert!(!placed.join("left").exists());
}

#[test]
fn takes_a_folder_out_of_the_way_before_it_removes_it_whatever_a_killed_agent_left() {
    let root = TempDir::new("toolchains-gone");
    leave(root.path(), ".staging-gone");
    let part = root.path().join("22.11.0");
    std::fs::create_dir(&part).unwrap();
    std::fs::write(part.join("node"), "node").unwrap();
    let gone = out_of_the_way(&part);
    assert!(!part.exists(), "a build would find it half removed");
    assert_eq!(std::fs::read_to_string(gone.join("node")).unwrap(), "node");
}
