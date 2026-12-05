//! `dockerfile.feature`: a Dockerfile read through the real adapter, with the precedence and warnings a deploy
//! gets (decision 0077).

use cucumber::gherkin::Step;
use cucumber::{given, then};
use weft_domain::ConfigKind;

use crate::world::Weft;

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
