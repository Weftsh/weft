use std::path::Path;

use weft_testkit::TempDir;

use super::{Page, inject, inject_page, is_id, snippet};

const ID: &str = "of57t";

fn page(body: &str) -> Vec<u8> {
    format!("<!doctype html>\n<html>\n<head>\n<title>t</title>\n</head>\n<body>{body}</body>\n</html>\n")
        .into_bytes()
}

#[test]
fn puts_the_snippet_before_the_head_close_with_the_id_in_it() {
    let Page::Added(put) = inject_page(&page("hello"), ID) else { panic!("the page took no pixel") };
    let put = String::from_utf8(put).unwrap();
    let at = put.find("twq('config','of57t')").expect("the ID is in the page");
    let head = put.find("</head>").expect("the page kept its head");
    assert!(at < head, "the snippet stands before </head>: {put}");
    assert!(put.contains("https://static.ads-twitter.com/uwt.js"), "the loader is X's: {put}");
    assert_eq!(put.matches("twq('config'").count(), 1, "one config line: {put}");
    assert!(put.ends_with("<body>hello</body>\n</html>\n"), "the rest of the page is untouched: {put}");
}

#[test]
fn matches_the_head_close_in_any_case_and_with_white_space() {
    for close in ["</HEAD>", "</Head>", "</head >", "</head\n>"] {
        let source = format!("<html><head><title>t</title>{close}<body></body></html>");
        let Page::Added(put) = inject_page(source.as_bytes(), ID) else {
            panic!("{close} was not found");
        };
        let put = String::from_utf8(put).unwrap();
        assert!(put.find("twq('config'").unwrap() < put.find(close).unwrap(), "{close}: {put}");
    }
}

#[test]
fn a_second_pass_leaves_a_page_that_carries_the_pixel_as_it_is() {
    let Page::Added(once) = inject_page(&page("hello"), ID) else { panic!("the page took no pixel") };
    assert_eq!(inject_page(&once, ID), Page::Already);
    // And one a person put in by hand, from X's own instructions, is left alone too.
    let by_hand = format!("<head>{}</head>", snippet(ID));
    assert_eq!(inject_page(by_hand.as_bytes(), ID), Page::Already);
}

#[test]
fn a_page_with_no_head_close_is_left_and_said_so() {
    assert_eq!(inject_page(b"<html><body>no head at all</body></html>", ID), Page::NoHead);
    assert_eq!(inject_page(b"", ID), Page::NoHead);
    // A `</head` that never closes is not one.
    assert_eq!(inject_page(b"<head></head", ID), Page::NoHead);
}

#[test]
fn an_id_is_the_characters_x_gives_and_no_others() {
    for id in ["of57t", "ABC123", "a-b_c"] {
        assert!(is_id(id), "{id}");
    }
    for id in ["", "a b", "a'b", "a\"b", "a;b", "a</script>", "é"] {
        assert!(!is_id(id), "{id:?}");
    }
}

fn write(dir: &Path, path: &str, contents: &str) {
    let path = dir.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

fn read(dir: &Path, path: &str) -> String {
    std::fs::read_to_string(dir.join(path)).unwrap()
}

#[test]
fn puts_the_pixel_in_every_html_file_under_a_folder_and_nothing_else() {
    let work = TempDir::new("weft-pixel");
    write(work.path(), "index.html", &String::from_utf8(page("home")).unwrap());
    write(work.path(), "about/index.html", &String::from_utf8(page("about")).unwrap());
    write(work.path(), "notes.txt", "<head></head> not a page");
    write(work.path(), "style.css", "</head>");
    let put = inject(work.path(), ID, &|_| false).unwrap();
    assert_eq!(put.added, 2, "{put:?}");
    assert_eq!(put.no_head, 0, "{put:?}");
    for path in ["index.html", "about/index.html"] {
        let put = read(work.path(), path);
        assert_eq!(put.matches("twq('config','of57t')").count(), 1, "{path}: {put}");
    }
    assert_eq!(read(work.path(), "notes.txt"), "<head></head> not a page");
    assert_eq!(read(work.path(), "style.css"), "</head>");
    // A second pass over the folder changes nothing.
    let again = inject(work.path(), ID, &|_| false).unwrap();
    assert_eq!(again.added, 0, "{again:?}");
    assert_eq!(again.already, 2, "{again:?}");
}

#[test]
fn counts_a_page_with_no_head_close_and_leaves_it() {
    let work = TempDir::new("weft-pixel-no-head");
    write(work.path(), "bare.html", "<html><body>bare</body></html>");
    let put = inject(work.path(), ID, &|_| false).unwrap();
    assert_eq!(put.no_head, 1, "{put:?}");
    assert_eq!(read(work.path(), "bare.html"), "<html><body>bare</body></html>");
}

#[test]
fn does_not_go_into_a_folder_the_caller_names_nor_through_a_link() {
    let work = TempDir::new("weft-pixel-never");
    write(work.path(), "kept/index.html", &String::from_utf8(page("kept")).unwrap());
    write(work.path(), "index.html", &String::from_utf8(page("home")).unwrap());
    let elsewhere = TempDir::new("weft-pixel-elsewhere");
    write(elsewhere.path(), "secret.html", &String::from_utf8(page("secret")).unwrap());
    std::os::unix::fs::symlink(elsewhere.path(), work.path().join("linked")).unwrap();
    std::os::unix::fs::symlink(elsewhere.path().join("secret.html"), work.path().join("one.html")).unwrap();
    let put = inject(work.path(), ID, &|name| name == "kept").unwrap();
    assert_eq!(put.added, 1, "only the folder's own page: {put:?}");
    assert!(!read(work.path(), "kept/index.html").contains("twq("));
    assert!(!read(elsewhere.path(), "secret.html").contains("twq("), "nothing through the link");
    assert!(
        std::fs::symlink_metadata(work.path().join("one.html")).unwrap().file_type().is_symlink(),
        "a page that is a link is left a link"
    );
}

#[test]
fn a_folder_that_is_not_there_has_no_pages_and_is_not_an_error() {
    let work = TempDir::new("weft-pixel-missing");
    let put = inject(&work.path().join("missing"), ID, &|_| false).unwrap();
    assert_eq!(put.added + put.already + put.no_head, 0);
}
