//! The `RepoFiles` contract: `weft_testkit::repo_files_contract!(|holds, folder| make(..))`, where `make` gives a
//! checkout that holds each of `holds` at its path, read from its folder `folder` (its top for an empty one), and
//! anything that must live as long as it.

use weft_ports::{ConfigError, LARGEST_REPO_FILE, RepoFiles};

/// What a checkout holds at a path.
#[derive(Debug, Clone, Copy)]
pub enum Holds {
    Text(&'static str),
    /// A file of this many bytes, whatever they are.
    Bytes(u64),
    /// A link to a folder that is there, outside the repository, with a file `secret.txt` in it.
    LinkOut,
}

pub type Checkout = [(&'static str, Holds)];

/// A build can leave a file of any size where one is looked for: it is not read, and never taken for one that is not
/// there.
pub fn reads_a_file_up_to_the_largest_and_says_which_was_larger<F: RepoFiles, G>(
    make: impl Fn(&Checkout, &str) -> (F, G),
) {
    let holds = [
        ("vercel.json", Holds::Text("{}")),
        ("whole.json", Holds::Bytes(LARGEST_REPO_FILE)),
        ("larger.json", Holds::Bytes(LARGEST_REPO_FILE + 1)),
        ("largest.json", Holds::Bytes(LARGEST_REPO_FILE + 2)),
    ];
    let (files, _guard) = make(&holds, "");
    assert_eq!(files.read("vercel.json"), Some(b"{}".to_vec()));
    let whole = files.read("whole.json").map(|bytes| bytes.len() as u64);
    assert_eq!(whole, Some(LARGEST_REPO_FILE), "the largest there may be is read whole");
    assert_eq!((files.read("missing.json"), files.unread()), (None, None), "not there is not too large");
    assert_eq!((files.read("larger.json"), files.read("largest.json")), (None, None));
    assert!(files.exists("larger.json"));
    let Some(ConfigError::Invalid { file, message }) = files.unread() else { panic!("nothing said of it") };
    assert_eq!(file, "larger.json", "the first of them");
    assert!(message.contains("32 MB"), "{message}");
}

/// An app in a folder of a workspace reads the workspace's lockfile through its parents.
pub fn says_what_was_too_large_in_a_folder_above<F: RepoFiles, G>(make: impl Fn(&Checkout, &str) -> (F, G)) {
    let holds = [
        ("apps/web/package.json", Holds::Text("{}")),
        ("pnpm-lock.yaml", Holds::Bytes(LARGEST_REPO_FILE + 1)),
    ];
    let (files, _guard) = make(&holds, "apps/web");
    let apps = files.parent().expect("apps is above apps/web");
    let top = apps.parent().expect("the top is above apps");
    assert_eq!(top.read("pnpm-lock.yaml"), None);
    let said = files.unread();
    assert!(matches!(&said, Some(ConfigError::Invalid { file, .. }) if file == "pnpm-lock.yaml"), "{said:?}");
}

/// A repository can commit its root directory as a link to anywhere on the server.
pub fn reads_nothing_of_a_folder_that_is_a_link_out_and_says_it_is_one<F: RepoFiles, G>(
    make: impl Fn(&Checkout, &str) -> (F, G),
) {
    let holds = [("app/index.html", Holds::Text("<h1>")), ("out", Holds::LinkOut)];
    let (files, _guard) = make(&holds, "");
    assert!(files.leads_out("out"));
    for stays in ["", "app", "app/index.html", "missing"] {
        assert!(!files.leads_out(stays), "{stays:?}");
    }
    let (linked, _guard) = make(&holds, "out");
    assert!(linked.leads_out(""));
    assert_eq!(linked.read("secret.txt"), None);
    assert!(!linked.exists("secret.txt") && linked.list("").is_empty());
}

/// A repository can commit a file Weft reads, its Dockerfile say, as a link to anything on the server.
pub fn says_which_file_was_a_link_out_and_never_that_it_is_not_there<F: RepoFiles, G>(
    make: impl Fn(&Checkout, &str) -> (F, G),
) {
    let holds = [("package.json", Holds::Text("{}")), ("Dockerfile", Holds::LinkOut)];
    let (files, _guard) = make(&holds, "");
    assert!(files.read("package.json").is_some() && files.read("vercel.json").is_none());
    assert_eq!(files.unread(), None, "not there is no link");
    assert_eq!(files.read("Dockerfile"), None);
    assert_eq!(files.unread(), Some(ConfigError::leads_out("Dockerfile")));
}

#[macro_export]
macro_rules! repo_files_contract {
    ($make:expr) => {
        mod repo_files_contract {
            #[allow(unused_imports)]
            use super::*;

            $crate::__repo_files_cases!($make;
                reads_a_file_up_to_the_largest_and_says_which_was_larger,
                says_what_was_too_large_in_a_folder_above,
                says_which_file_was_a_link_out_and_never_that_it_is_not_there,
                reads_nothing_of_a_folder_that_is_a_link_out_and_says_it_is_one
            );
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __repo_files_cases {
    ($make:expr; $($case:ident),+) => {
        $(
            #[test]
            fn $case() {
                $crate::repo_files::$case($make);
            }
        )+
    };
}
