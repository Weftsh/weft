//! The `ImageBuilder` contract: `weft_testkit::image_builder_contract!(make())`. Every image is built `FROM
//! scratch`, so no builder needs the network or a registry.

use std::path::Path;
use std::time::Duration;

use weft_domain::ImageConfig;
use weft_domain::build_cache::{CacheKind, ImageCache};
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
        cache: ImageCache::Project("prj_contract", CacheKind::Production),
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

/// The filesystem goes in a folder of the revision that may not be there yet (`.weft-image/rootfs`), and the
/// app's user, never the agent's, must pass through every folder above it to start from it: the builder makes
/// them as every folder of a build is made, not for its own user alone. When that path sits inside the build
/// context, the builder stages the export outside first so `COPY . .` never sees `.weft-image`.
pub fn makes_the_folders_above_the_filesystem_open_to_pass_through(builder: &impl ImageBuilder) {
    use std::os::unix::fs::PermissionsExt;
    let (context, outer) = context(&[("Dockerfile", DOCKERFILE), ("hello.txt", "hi\n")]);
    let rootfs = outer.path().join(".weft-image/rootfs");
    let tag = "localhost/weft-contract-folders:latest";
    builder.build(&ImageBuild { rootfs: &rootfs, ..build(tag, &context, &outer, &[]) }).unwrap();
    let mode = std::fs::metadata(rootfs.parent().unwrap()).unwrap().permissions().mode();
    assert_eq!(mode & 0o011, 0o011, "{:o}: closed to the app's user", mode & 0o777);
    assert!(rootfs.join("srv/hello.txt").is_file());
}

/// A repository may commit `.weft-image` as a link to anywhere the agent's user may write (another project's build, the
/// agent's own programs): the image's filesystem goes in the checkout all the same, and what the link led to is left
/// as it was.
pub fn writes_through_no_link_at_the_folder_of_the_filesystem(builder: &impl ImageBuilder) {
    let dir = TempDir::new("image-checkout");
    let victim = dir.path().join("victim");
    std::fs::create_dir_all(victim.join("rootfs")).unwrap();
    std::fs::write(victim.join("rootfs/kept.txt"), "another project's\n").unwrap();
    let checkout = dir.path().join("revision");
    std::fs::create_dir_all(&checkout).unwrap();
    std::fs::write(checkout.join("Dockerfile"), DOCKERFILE).unwrap();
    std::fs::write(checkout.join("hello.txt"), "hi\n").unwrap();
    std::os::unix::fs::symlink(&victim, checkout.join(".weft-image")).unwrap();
    let rootfs = checkout.join(ImageConfig::ROOTFS);
    let build = ImageBuild {
        context: &checkout,
        dockerfile: "Dockerfile",
        tag: "localhost/weft-contract-link:latest",
        cache: ImageCache::Project("prj_contract", CacheKind::Production),
        args: &[],
        rootfs: &rootfs,
        timeout: Duration::from_secs(120),
        output: None,
    };
    builder.build(&build).unwrap();
    assert_eq!(names(&victim), ["rootfs"], "something was written where the link leads");
    assert_eq!(names(&victim.join("rootfs")), ["kept.txt"], "another's filesystem was replaced");
    assert_eq!(names(dir.path()), ["revision", "victim"], "the export was left behind");
    let real = std::fs::canonicalize(&rootfs).unwrap();
    assert!(real.starts_with(std::fs::canonicalize(&checkout).unwrap()), "{}", real.display());
    assert!(rootfs.join("srv/hello.txt").is_file(), "the image is not where it runs from");
}

fn names(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder).unwrap();
    let mut names: Vec<String> =
        entries.map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

/// Production's image is out of the reach of a preview's build, whose Dockerfile any branch may hold, and of another
/// project's: neither can name it to copy what is in it, build arguments and all, nor take its name from it.
pub fn reads_nothing_another_projects_or_kinds_builds_left(builder: &impl ImageBuilder) {
    let tag = "localhost/weft-contract-apart:latest";
    let (production, rootfs) = context(&[("Dockerfile", DOCKERFILE), ("hello.txt", "production's\n")]);
    builder.build(&build(tag, &production, &rootfs, &[])).unwrap();
    // By the store alone: a name not there would be asked of a registry, again and again.
    let copying = format!("FROM scratch\nCOPY --from=containers-storage:{tag} /srv/hello.txt /got.txt\n");
    for cache in [
        ImageCache::Project("prj_contract", CacheKind::Previews),
        ImageCache::Project("prj_other", CacheKind::Production),
    ] {
        let (preview, rootfs) = context(&[("Dockerfile", &copying)]);
        let built = builder.build(&ImageBuild { cache, ..build(tag, &preview, &rootfs, &[]) });
        assert!(matches!(built, Err(ImageBuildError::Failed(_))), "{cache:?}: {built:?}");
        assert!(!rootfs.path().join("got.txt").exists(), "{cache:?}");
    }
}

/// What a Dockerfile names, the builder itself fetches: never from the loopback of the server it builds on, where the
/// team's apps and the agent listen for the server's own programs alone.
pub fn fetches_nothing_from_the_loopback_of_the_server(builder: &impl ImageBuilder) {
    let listener = std::net::TcpListener::bind(("127.0.0.1", crate::free_port())).unwrap();
    let page = format!("http://{}/latest/meta-data", listener.local_addr().unwrap());
    let (context, rootfs) = context(&[("Dockerfile", &format!("FROM scratch\nADD {page} /got\n"))]);
    let short = ImageBuild {
        timeout: Duration::from_secs(20),
        ..build("localhost/weft-contract-loopback:latest", &context, &rootfs, &[])
    };
    let built = builder.build(&short);
    assert!(matches!(built, Err(ImageBuildError::Failed(_))), "{built:?}");
    listener.set_nonblocking(true).unwrap();
    assert!(listener.accept().is_err(), "it asked for {page}");
}

/// Where the disk is short, the agent has the builder give up what makes the next build fast. It gives up nothing while
/// there is room, and all it can where there is not; whatever went, the next build is made as the one before.
pub fn builds_as_before_once_it_gave_up_all_it_kept(builder: &impl ImageBuilder) {
    let (context, rootfs) = context(&[("Dockerfile", DOCKERFILE), ("hello.txt", "hi\n")]);
    let build = build("localhost/weft-contract-room:latest", &context, &rootfs, &[]);
    let first = builder.build(&build).unwrap();
    assert!(!builder.make_room(&|| true), "it gave something up while there was room");
    builder.make_room(&|| false);
    assert!(
        !builder.make_room(&|| false),
        "it kept something it could have given up, or says so for nothing"
    );
    assert_eq!(builder.build(&build).unwrap(), first);
    assert!(rootfs.path().join("srv/hello.txt").is_file());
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

            #[test]
            fn makes_the_folders_above_the_filesystem_open_to_pass_through() {
                $crate::image_builder::makes_the_folders_above_the_filesystem_open_to_pass_through(&$make);
            }

            #[test]
            fn writes_through_no_link_at_the_folder_of_the_filesystem() {
                $crate::image_builder::writes_through_no_link_at_the_folder_of_the_filesystem(&$make);
            }

            #[test]
            fn fetches_nothing_from_the_loopback_of_the_server() {
                $crate::image_builder::fetches_nothing_from_the_loopback_of_the_server(&$make);
            }

            #[test]
            fn builds_as_before_once_it_gave_up_all_it_kept() {
                $crate::image_builder::builds_as_before_once_it_gave_up_all_it_kept(&$make);
            }

            #[test]
            fn reads_nothing_another_projects_or_kinds_builds_left() {
                $crate::image_builder::reads_nothing_another_projects_or_kinds_builds_left(&$make);
            }
        }
    };
}
