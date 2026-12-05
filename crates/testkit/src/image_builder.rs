//! The `ImageBuilder` contract: `weft_testkit::image_builder_contract!(make())`. Every image is built `FROM
//! scratch`, so no builder needs the network or a registry.

use std::time::Duration;

use weft_ports::{ImageBuild, ImageBuildError, ImageBuilder};

use crate::TempDir;

const DOCKERFILE: &str = r#"# An image with nothing in it but one file
FROM scratch
ARG WHO
COPY hello.txt /srv/hello.txt
WORKDIR /srv
ENV GREETING=hello-${WHO} \
    PLAIN=yes
EXPOSE 3000 53/udp
ENTRYPOINT ["/srv/run"]
CMD ["--port", "3000"]
"#;

/// A context holding `files`, and an empty folder for the image's filesystem.
fn context(files: &[(&str, &str)]) -> (TempDir, TempDir) {
    let context = TempDir::new("image-context");
    for (path, text) in files {
        std::fs::write(context.path().join(path), text).unwrap();
    }
    (context, TempDir::new("image-rootfs"))
}

/// Each case's image has a tag of its own: cases run at once, and an image tagged by one would be read by another.
fn build<'a>(
    tag: &'a str,
    context: &'a TempDir,
    rootfs: &'a TempDir,
    args: &'a [(String, String)],
) -> ImageBuild<'a> {
    ImageBuild {
        context: context.path(),
        dockerfile: "Dockerfile",
        tag,
        args,
        rootfs: rootfs.path(),
        timeout: Duration::from_secs(120),
        output: None,
    }
}

pub fn builds_the_filesystem_and_says_how_it_runs(builder: &impl ImageBuilder) {
    let (context, rootfs) = context(&[("Dockerfile", DOCKERFILE), ("hello.txt", "hello from the image\n")]);
    let args = [("WHO".to_owned(), "world".to_owned()), ("UNDECLARED".to_owned(), "x".to_owned())];
    let config =
        builder.build(&build("localhost/weft-contract-builds:latest", &context, &rootfs, &args)).unwrap();
    let copied = std::fs::read_to_string(rootfs.path().join("srv/hello.txt")).unwrap();
    assert_eq!(copied, "hello from the image\n");
    assert_eq!(config.entrypoint, ["/srv/run"]);
    assert_eq!(config.cmd, ["--port", "3000"]);
    assert_eq!(config.working_dir.as_deref(), Some("/srv"));
    assert_eq!(config.exposed_ports, [3000], "TCP alone");
    let env = |key: &str| config.env.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
    assert_eq!(env("GREETING"), Some("hello-world"), "an ARG the Dockerfile declares: {:?}", config.env);
    assert_eq!(env("PLAIN"), Some("yes"));
    assert_eq!(env("UNDECLARED"), None, "an argument the Dockerfile does not declare is not in the image");
}

pub fn logs_each_step_of_the_build(builder: &impl ImageBuilder) {
    let (context, rootfs) = context(&[("Dockerfile", DOCKERFILE), ("hello.txt", "hi\n")]);
    let log = TempDir::new("image-log");
    let path = log.path().join("build.log");
    let tag = "localhost/weft-contract-logs:latest";
    builder.build(&ImageBuild { output: Some(&path), ..build(tag, &context, &rootfs, &[]) }).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("COPY hello.txt /srv/hello.txt"), "{text}");
}

pub fn says_why_a_dockerfile_did_not_build(builder: &impl ImageBuilder) {
    let (context, rootfs) = context(&[("Dockerfile", "FROM scratch\nCOPY missing.txt /missing.txt\n")]);
    match builder.build(&build("localhost/weft-contract-fails:latest", &context, &rootfs, &[])) {
        Err(ImageBuildError::Failed(why)) => assert!(why.contains("missing.txt"), "{why}"),
        other => panic!("not refused as a failed build: {other:?}"),
    }
}

#[macro_export]
macro_rules! image_builder_contract {
    ($make:expr) => {
        mod image_builder_contract {
            #[allow(unused_imports)]
            use super::*;

            #[test]
            fn builds_the_filesystem_and_says_how_it_runs() {
                $crate::image_builder::builds_the_filesystem_and_says_how_it_runs(&$make);
            }

            #[test]
            fn logs_each_step_of_the_build() {
                $crate::image_builder::logs_each_step_of_the_build(&$make);
            }

            #[test]
            fn says_why_a_dockerfile_did_not_build() {
                $crate::image_builder::says_why_a_dockerfile_did_not_build(&$make);
            }
        }
    };
}
