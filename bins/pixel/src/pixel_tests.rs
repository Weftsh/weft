use weft_testkit::TempDir;

use super::put;

fn page() -> String {
    "<!doctype html>\n<html>\n<head>\n<title>t</title>\n</head>\n<body>home</body>\n</html>\n".to_owned()
}

#[test]
fn a_missing_or_empty_id_puts_nothing_and_still_succeeds() {
    let work = TempDir::new("weft-pixel-unset");
    std::fs::write(work.path().join("index.html"), page()).unwrap();
    for id in [None, Some(""), Some("  ")] {
        put(Some(work.path().to_str().unwrap()), id).unwrap();
        let left = std::fs::read_to_string(work.path().join("index.html")).unwrap();
        assert_eq!(left, page(), "{id:?}");
    }
}

#[test]
fn an_id_puts_the_pixel_in_the_folders_pages_once() {
    let work = TempDir::new("weft-pixel-set");
    std::fs::create_dir_all(work.path().join("guide")).unwrap();
    std::fs::write(work.path().join("index.html"), page()).unwrap();
    std::fs::write(work.path().join("guide/index.html"), page()).unwrap();
    let folder = work.path().to_str().unwrap().to_owned();
    put(Some(&folder), Some("of57t")).unwrap();
    put(Some(&folder), Some("of57t")).unwrap();
    for path in ["index.html", "guide/index.html"] {
        let put = std::fs::read_to_string(work.path().join(path)).unwrap();
        assert_eq!(put.matches("twq('config','of57t')").count(), 1, "{path}: {put}");
    }
}

#[test]
fn a_foreign_id_and_a_missing_folder_are_refused() {
    assert!(put(Some("anywhere"), Some("not an id'")).is_err());
    assert!(put(None, Some("of57t")).is_err());
}
