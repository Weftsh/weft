use std::sync::Mutex;

use weft_domain::ImageConfig;
use weft_ports::{ImageBuild, ImageBuildError};
use weft_testkit::TempDir;

use super::*;

const IMAGE: &str = "docker.io/library/ruby:3.3.14-bookworm@sha256:0123456789abcdef";

/// Builds Ruby's image as buildah would, its filesystem holding a `ruby`; records each build, or fails them all.
#[derive(Default)]
struct Images {
    built: Mutex<Vec<(String, String)>>,
    failing: bool,
}

impl ImageBuilder for Images {
    fn build(&self, build: &ImageBuild<'_>) -> Result<ImageConfig, ImageBuildError> {
        let dockerfile = std::fs::read_to_string(build.context.join(build.dockerfile)).unwrap();
        self.built.lock().unwrap().push((dockerfile, build.tag.to_owned()));
        if self.failing {
            return Err(ImageBuildError::Failed("pull access denied".to_owned()));
        }
        let ruby = build.rootfs.join("usr/local/bin/ruby");
        std::fs::create_dir_all(ruby.parent().unwrap()).unwrap();
        std::fs::write(ruby, "ruby").unwrap();
        let env = vec![("LANG".to_owned(), "C.UTF-8".to_owned())];
        Ok(ImageConfig { env, ..ImageConfig::default() })
    }
}

#[test]
fn builds_rubys_system_from_its_image_once_and_keeps_it_for_every_build_after() {
    let data = TempDir::new("agent-systems");
    let images = Images::default();
    let first = prepared(data.path(), BuildSystem::Ruby, IMAGE, &images).unwrap();
    assert!(first.pulled);
    assert!(first.root.starts_with(data.path().join("ruby")), "{}", first.root.display());
    assert!(first.root.join("usr/local/bin/ruby").is_file());
    assert_eq!(first.image.env, [("LANG".to_owned(), "C.UTF-8".to_owned())]);
    assert_eq!(first.from, "docker.io/library/ruby:3.3.14-bookworm", "the log names it without its digest");
    let built = images.built.lock().unwrap().clone();
    assert_eq!(built, [(format!("FROM {IMAGE}\n"), "localhost/weft-system-ruby".to_owned())]);
    let kept = prepared(data.path(), BuildSystem::Ruby, IMAGE, &images).unwrap();
    assert!(!kept.pulled);
    assert_eq!((kept.root, kept.image), (first.root.clone(), first.image));
    assert_eq!(images.built.lock().unwrap().len(), 1, "built once");
    let other = prepared(data.path(), BuildSystem::Ruby, "ruby:3.4", &images).unwrap();
    assert!(other.pulled);
    assert_ne!(other.root, first.root, "another image is built beside it");
    assert_eq!(other.from, "ruby:3.4");
}

#[test]
fn says_why_rubys_system_could_not_be_built_and_keeps_nothing_of_it() {
    let data = TempDir::new("agent-systems-failing");
    let images = Images { failing: true, ..Images::default() };
    let failed = prepared(data.path(), BuildSystem::Ruby, IMAGE, &images);
    assert_eq!(failed, Err("Ruby's image: the image did not build: pull access denied".to_owned()));
    let again = prepared(data.path(), BuildSystem::Ruby, IMAGE, &images);
    assert!(again.is_err());
    assert_eq!(images.built.lock().unwrap().len(), 2, "tried again, not taken as kept");
}
