//! `dockerfile.feature`: a Dockerfile read through the real adapter, with the precedence and warnings a deploy
//! gets, and an app built from one by the real agent, its image made by a builder that runs nothing (decision 0077).

use cucumber::gherkin::Step;
use cucumber::{given, then};
use weft_domain::ConfigKind;

use crate::world::Weft;

/// An app whose image copies in the server `apps.feature`'s apps run, and runs it: as a plain process in the image's
/// filesystem, where the scenarios run apps, which listens on the `PORT` the agent gives it.
#[given(regex = r#"^the repository (\S+) is an app built from a Dockerfile that answers "([^"]+)"$"#)]
fn an_app_built_from_a_dockerfile(world: &mut Weft, repo: String, greeting: String) {
    let mut files = super::apps::app_files(&greeting);
    files.retain(|(path, _)| path != "Procfile");
    let dockerfile =
        "FROM python:3-alpine\nWORKDIR /srv\nCOPY . .\nEXPOSE 8000\nCMD [\"python3\", \"server.py\"]\n";
    files.push(("Dockerfile".to_owned(), dockerfile.to_owned()));
    world.repository = Some((repo, files));
}

#[given("a server that cannot build images is connected")]
async fn a_server_without_images(world: &mut Weft) {
    world.server_without_images = true;
    super::builds::connect(world).await;
}

#[given("a repository whose Dockerfile is")]
fn a_repository_whose_dockerfile_is(world: &mut Weft, step: &Step) {
    let text = step.docstring.clone().expect("this step needs a \"\"\" block");
    world.files.push(("Dockerfile".to_owned(), text.trim().to_owned()));
}

#[then("the configuration comes from the Dockerfile")]
fn it_comes_from_the_dockerfile(world: &mut Weft) {
    assert_eq!(world.spec().source, ConfigKind::Dockerfile);
}

#[then(expr = "the app's image is built from {string}")]
fn the_image_is_built_from(world: &mut Weft, file: String) {
    assert_eq!(world.spec().build.dockerfile.as_deref(), Some(file.as_str()));
}

#[then("nothing is filled in from package.json")]
fn nothing_is_filled_in(world: &mut Weft) {
    let build = &world.spec().build;
    assert_eq!(
        (&build.framework, &build.install_command, &build.build_command),
        (&None, &None, &None),
        "{build:?}"
    );
    assert!(world.spec().services.is_empty(), "the image says how it runs: {:?}", world.spec().services);
}
