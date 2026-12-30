//! Vercel lets go of a connection nothing was asked on for a while, and may do so just as the next call arrives:
//! an import, which is three calls or more, would then fail halfway.

use weft_testkit::closing::Closing;

use super::*;

/// What Vercel answers every call of an import here with: a project with no variables and no domains.
const PROJECT: &str = r#"{"id":"prj_7","name":"shop","envs":[],"domains":[]}"#;

#[test]
fn an_import_asks_on_no_connection_vercel_may_be_closing() {
    let vercel = Closing::after(1, PROJECT);
    let project = VercelApi::at(&vercel.url, &Trust::default())
        .read_blocking("the-teams-token", None, "shop")
        .expect("the project");
    assert_eq!(project.name, "shop");
    assert_eq!(vercel.arrived().len(), 3, "each call arrived once: {:?}", vercel.arrived());
}
