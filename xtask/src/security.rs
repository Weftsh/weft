//! Static checks each made for one hole a review found, so the hole cannot come back: each check has a file of its own
//! in `security/` and its reason there. `cargo xtask check` runs them all through `shape`, which `build.rs` writes from
//! the files that are there, so a check is added by adding its file and nothing else.

use std::path::Path;

include!(concat!(env!("OUT_DIR"), "/checks.rs"));

#[cfg(test)]
mod tests {
    /// The build finds the checks: this holds that it found them, and that each is asked.
    #[test]
    fn asks_every_check_that_is_there_once() {
        let written = include_str!(concat!(env!("OUT_DIR"), "/checks.rs"));
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/src/security");
        let mut checks = 0;
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if std::fs::read_to_string(&path).unwrap().contains("fn shape(") {
                let check = path.file_stem().unwrap().to_str().unwrap();
                let asked = format!("problems.extend({check}::shape(");
                assert_eq!(written.matches(&asked).count(), 1, "{check} is not asked once: {written}");
                checks += 1;
            }
        }
        assert!(checks > 2, "{written}");
    }
}
