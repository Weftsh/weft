//! nextest's arguments for the Rust tests that are shaken.

use std::collections::BTreeMap;

use super::{Test, by_a_macro};
use crate::{containers, images};

/// How many names one filter of nextest's holds: the system takes no argument over 128 KiB.
const NAMES: usize = 500;

/// nextest's arguments for these tests, wherever in their package they are: a module's path does not follow its file's.
pub(super) fn selection(tests: &[Test]) -> Vec<String> {
    let mut packages: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (package, name) in tests {
        let name = Some(name.as_str()).filter(|name| !by_a_macro(name));
        packages.entry(package).or_default().extend(name);
    }
    packages.retain(|_, names| !names.is_empty());
    let mut args = Vec::new();
    for (package, names) in packages {
        args.extend(["-p".to_owned(), package.to_owned()]);
        for names in names.chunks(NAMES) {
            let filter = format!("package(={package}) and test(/(^|::)({})$/)", names.join("|"));
            args.extend(["-E".to_owned(), filter]);
        }
    }
    args
}

/// nextest's arguments for the tests of that name in every package but those left out.
pub(super) fn everywhere(name: &str) -> Vec<String> {
    let filter = format!("test(/(^|::){name}$/)");
    let args = ["--workspace", "--exclude", containers::CRATE, "--exclude", images::CRATE, "-E", &filter];
    args.map(str::to_owned).to_vec()
}
