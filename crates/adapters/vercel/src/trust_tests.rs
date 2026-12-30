//! Whose word the client takes for Vercel's certificate (decision 2228): Mozilla's authorities', and where those refuse it,
//! those in the file the operator named.

use std::path::PathBuf;

use weft_testkit::own_authority::OwnAuthority;

use super::*;

fn vercel() -> OwnAuthority {
    OwnAuthority::start(|_| (200, r#"{"id":"prj_7","name":"shop","envs":[],"domains":[]}"#))
}

fn imported(url: &str, file: Option<PathBuf>) -> Result<ImportedProject, ImportError> {
    VercelApi::at(url, &Trust::new(file)).read_blocking("a-persons-token", None, "shop")
}

#[test]
fn imports_by_the_authority_the_operator_named() {
    let vercel = vercel();
    assert_eq!(imported(&vercel.url, Some(vercel.file())).expect("the project").name, "shop");
    assert_eq!(vercel.reached().len(), 3, "each call arrived once: {:?}", vercel.reached());
}

#[test]
fn is_refused_without_that_authority_and_vercel_hears_nothing() {
    let (vercel, another) = (vercel(), vercel());
    let missing = another.file().with_file_name("missing.pem");
    for file in [None, Some(another.file()), Some(missing)] {
        let names = file.as_ref().map(|file| file.display().to_string()).unwrap_or_default();
        let Err(ImportError::Unavailable(why)) = imported(&vercel.url, file) else {
            panic!("imported by a certificate nobody vouched for, with the file {names:?}")
        };
        assert!(why.contains("UnknownIssuer") && why.contains(&names), "{why}");
        assert!(!why.contains("a-persons-token"), "{why}");
    }
    assert_eq!(vercel.reached(), [""; 0]);
}
