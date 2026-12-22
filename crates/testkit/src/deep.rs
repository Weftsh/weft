//! A tree deeper than a path may be long, as an app can make one a folder at a time.

use std::path::Path;

/// Folders in folders, `depth` of them, at `top`. What takes it away is what is tested: the standard library's own
/// removal holds a folder open at each level, and a stack frame.
pub fn deep_tree(top: &Path, depth: usize) {
    const CHAIN: usize = 1_000;
    let building = top.with_extension("building");
    std::fs::create_dir(top).unwrap();
    let mut left = depth;
    while left > 0 {
        // What there is so far, moved to the end of a chain short enough to name.
        let chain = ["d"; CHAIN].get(..left.min(CHAIN)).unwrap().join("/");
        let end = building.join(&chain);
        std::fs::create_dir_all(end.parent().unwrap()).unwrap();
        std::fs::rename(top, end).unwrap();
        std::fs::rename(&building, top).unwrap();
        left -= left.min(CHAIN);
    }
}
