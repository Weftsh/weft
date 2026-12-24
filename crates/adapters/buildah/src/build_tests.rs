//! What buildah is handed of a build, and what the next one finds of it.

use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use std::time::Duration;

use super::super::testing::{Own, SHOP, With};
use super::*;
use weft_domain::build_cache::{CacheKind, ImageCache};
use weft_ports::{ImageBuilder, LARGEST_REPO_FILE};
use weft_testkit::TempDir;

/// A project's variables the Dockerfile does not declare as ARG are not handed to buildah, so its warning
/// "one or more build args were not consumed: [...]" never names a secret variable in the build log; the
/// ones it declares still reach the build.
#[test]
fn keeps_undeclared_secret_variables_out_of_the_build_and_its_log() {
    let own = Own::new("args");
    let text = "FROM scratch\nARG GREETING=unset\nENV GREETING=$GREETING\n";
    let args = [("GREETING", "hello"), ("SECRET_KEY", "s3cr3t"), ("DATABASE_URL", "p")]
        .map(|(k, v)| (k.to_owned(), v.to_owned()));
    let checkout = own.checkout("shop", &[("Dockerfile", text)]);
    let built = own.build_as(&checkout, With { args: &args, ..With::default() });
    let (config, text) = (built.config.unwrap(), built.log);
    assert!(!text.contains("not consumed"), "{text}");
    assert!(!text.contains("SECRET_KEY") && !text.contains("DATABASE_URL"), "{text}");
    let env = |key: &str| config.env.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
    assert_eq!(env("GREETING"), Some("hello"), "a declared ARG reaches the build: {:?}", config.env);
}

#[test]
fn hands_build_arguments_over_in_a_file_only_its_user_can_read() {
    let args = [("TOKEN", "s3cr3t"), ("MULTI", "two\nlines"), ("A=B", "c")]
        .map(|(k, v)| (k.to_owned(), v.to_owned()));
    let own = private().unwrap();
    let path = own.join("args");
    write_args(&path, &args).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "TOKEN=s3cr3t\n");
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!((mode(&path), mode(own.path())), (0o600, 0o700));
    drop(own);
    assert!(!path.exists(), "removed once the build is done");
}

/// buildah puts a Dockerfile whose name ends in `.in` through the C preprocessor, and `#include` reads any file of the
/// server's the agent can.
#[test]
fn reads_no_file_of_the_servers_into_a_dockerfile_whatever_it_is_called() {
    let own = Own::new("include");
    let key = own.dir.path().join("agent-key");
    std::fs::write(&key, "s3cr3t").unwrap();
    let text = format!("FROM scratch\n#include \"{}\"\nCOPY hello /hello\n", key.display());
    let checkout = own.checkout("shop", &[("Dockerfile.in", &text), ("hello", "hi")]);
    let built = own.build_as(&checkout, With { dockerfile: "Dockerfile.in", ..With::default() });
    assert!(!built.log.contains("s3cr3t"), "{}", built.log);
    assert_eq!(built.file("hello"), "hi", "a comment, as in any Dockerfile");
}

/// What buildah cannot make out in a Dockerfile it prints in the build's log.
#[test]
fn reads_no_file_a_link_in_the_repository_leads_to() {
    let own = Own::new("link");
    let key = own.dir.path().join("agent-key");
    std::fs::write(&key, "s3cr3t").unwrap();
    let checkout = own.checkout("shop", &[("real", "FROM scratch\nCOPY real /real\n")]);
    std::os::unix::fs::symlink(&key, checkout.join("Dockerfile")).unwrap();
    let built = own.build(&checkout);
    assert!(matches!(&built.config, Err(ImageBuildError::Failed(why)) if why.contains("link")), "{built:?}");
    assert!(!built.log.contains("s3cr3t"));
    // One to a file of the project's is as good as the file.
    std::fs::remove_file(checkout.join("Dockerfile")).unwrap();
    std::os::unix::fs::symlink("real", checkout.join("Dockerfile")).unwrap();
    assert!(own.build(&checkout).file("real").contains("FROM scratch"));
}

#[test]
fn leaves_out_what_the_dockerfiles_own_ignore_file_names() {
    let own = Own::new("ignore");
    let files = [
        ("web.Dockerfile", "FROM scratch\nCOPY . /srv/\n"),
        ("web.Dockerfile.dockerignore", "secret\n"),
        (".dockerignore", "app\n"),
        ("app", "app"),
        ("secret", "s3cr3t"),
    ];
    let checkout = own.checkout("shop", &files);
    let built = own.build_as(&checkout, With { dockerfile: "web.Dockerfile", ..With::default() });
    assert_eq!(built.file("srv/app"), "app");
    assert!(!built.rootfs.join("srv/secret").exists(), "{}", built.log);
    let built = own.build(&own.checkout("shop", &[("Dockerfile", "FROM scratch\nCOPY . /srv/\n")]));
    assert!(!built.rootfs.join("srv/app").exists(), "the folder's own, where the Dockerfile has none");
}

/// The agent reads it, outside the build's memory limit, after the project's own commands ran: they may have left a file
/// of any size there, or a pipe that nothing is ever written to.
#[test]
fn reads_a_dockerfile_and_its_ignore_file_only_where_it_is_a_file_and_not_too_large() {
    let dir = TempDir::new("buildah-large");
    let context = dir.path().canonicalize().unwrap();
    // How much of the Dockerfile is read, once `name` is a file of so many bytes.
    let left = |name: &str, bytes: u64| {
        std::fs::File::create(context.join(name)).and_then(|file| file.set_len(bytes)).unwrap();
        hand_over_dockerfile(&context, "Dockerfile", &private().unwrap()).map(|text| text.len() as u64)
    };
    let refused = |name: &str, why: &str| Err(ImageBuildError::Failed(format!("{name} is {why}")));
    let large = "larger than 32 MB, more than Weft reads of one file";
    assert_eq!(left("Dockerfile", LARGEST_REPO_FILE), Ok(LARGEST_REPO_FILE));
    assert_eq!(left("Dockerfile", LARGEST_REPO_FILE + 1), refused("Dockerfile", large));
    assert_eq!(left("Dockerfile", 0), Ok(0));
    assert_eq!(left("Dockerfile.dockerignore", LARGEST_REPO_FILE), Ok(0));
    let ignore = left("Dockerfile.dockerignore", LARGEST_REPO_FILE + 1);
    assert_eq!(ignore, refused("Dockerfile.dockerignore", large));
    std::fs::remove_file(context.join("Dockerfile.dockerignore")).unwrap();
    for of_the_project in [".containerignore", ".dockerignore"] {
        assert_eq!(left(of_the_project, LARGEST_REPO_FILE), Ok(0));
        assert_eq!(left(of_the_project, LARGEST_REPO_FILE + 1), refused(of_the_project, large));
        std::fs::remove_file(context.join(of_the_project)).unwrap();
    }
    let pipe = context.join("Dockerfile");
    std::fs::remove_file(&pipe).unwrap();
    assert!(Command::new("mkfifo").arg(&pipe).status().unwrap().success());
    // Read as a file it says this; were nothing written, the agent would wait for good.
    std::thread::spawn(move || std::fs::write(pipe, "FROM scratch\n"));
    let piped = hand_over_dockerfile(&context, "Dockerfile", &private().unwrap()).map(|_| 0);
    assert_eq!(piped, refused("Dockerfile", "not a file"));
}

/// What a project's build keeps is there for its next one, layers and cache mounts alike, and for no other's: any
/// branch's Dockerfile could otherwise leave what production's next image is made of.
#[test]
fn starts_from_what_builds_like_it_left_and_nothing_another_did() {
    let own = Own::new("caches").with_base();
    let step = |note: &str| {
        format!(
            "FROM localhost/base\nRUN --mount=type=cache,target=/npm \\\n\
             \x20 if [ -e /npm/left ]; then read -r l </npm/left; fi; echo ${{l:-nothing}} >/found; echo {note} >/npm/left\n"
        )
    };
    let previews = ImageCache::Project("prj_shop", CacheKind::Previews);
    let other = ImageCache::Project("prj_other", CacheKind::Production);
    let found = |note: &str, cache: ImageCache<'_>| {
        let checkout = own.checkout("shop", &[("Dockerfile", &step(note))]);
        own.build_as(&checkout, With { cache, ..With::default() }).file("found").trim().to_owned()
    };
    assert_eq!(found("a-previews", previews), "nothing");
    assert_eq!(found("productions", SHOP), "nothing", "a preview's cache reached production");
    assert_eq!(found("anothers", other), "nothing", "a project's cache reached another's");
    assert_eq!(found("productions-second", SHOP), "productions", "its own is warm");
    let again = own.build(&own.checkout("shop", &[("Dockerfile", &step("productions-second"))]));
    assert!(again.log.contains("Using cache"), "{}", again.log);
}

/// buildah takes a short name for any image it has whose name ends in it, before it asks a registry: in a `FROM`, in a
/// `COPY --from`, in a step's mount.
#[test]
fn is_given_no_image_another_projects_dockerfile_named_whose_name_ends_like_one_of_its_own() {
    let (theirs, official) = ("x.example/a/node:22", "docker.io/library/node:22");
    let own = Own::with_registries("bases-apart", &[theirs, official]).with_base();
    let build = |dockerfile: &str, cache: ImageCache<'_>| {
        own.build_as(&own.checkout("shop", &[("Dockerfile", dockerfile)]), With { cache, ..With::default() })
    };
    let others = ImageCache::Project("prj_other", CacheKind::Production);
    assert_eq!(build(&format!("FROM {theirs}\nCOPY Dockerfile /\n"), others).file("who"), theirs);
    let mount = "RUN --mount=type=bind,from=node:22,target=/node read -r who </node/who; echo -n $who >/who";
    for step in [mount, "COPY --from=node:22 /who /who"] {
        let built = build(&format!("FROM localhost/base\n{step}\n"), SHOP);
        assert_eq!(built.file("who"), official, "{}", built.log);
    }
    let built = build("FROM node:22\nCOPY Dockerfile /\n", SHOP);
    assert_eq!(built.file("who"), official, "{}", built.log);
}

/// buildah stops at a layer made on an image it is not given, whatever the Dockerfile says by now: a project's last build
/// left some on the one its Dockerfile named before.
#[test]
fn builds_on_after_moving_to_another_base_image_and_leaves_the_one_before() {
    let (before, after) = ("a.example/one:1", "b.example/two:1");
    let own = Own::with_registries("bases-moved", &[before, after]);
    let build = |from: &str, copies: &str| {
        let dockerfile = format!("FROM {from}\nCOPY {copies} /\n");
        own.build(&own.checkout("shop", &[("Dockerfile", &dockerfile)]))
    };
    let reads = || -> Vec<PathBuf> { own.store(SHOP).bases().iter().map(Store::pulled).collect() };
    let pulled = |image: &str| own.buildah.stores.base(image).unwrap().pulled();
    assert_eq!(build(before, "Dockerfile").file("who"), before);
    assert!(
        matches!(build(after, "missing").config, Err(ImageBuildError::Failed(why)) if why.contains("missing"))
    );
    assert_eq!(reads(), [pulled(before)], "its last image is made from it");
    assert_eq!(build(after, "Dockerfile").file("who"), after);
    assert_eq!(reads(), [pulled(after)], "nothing is made from the one before any more");
    let again = build(after, "Dockerfile").log;
    assert!(again.contains("Using cache") && !again.contains("$ buildah pull"), "{again}");
}

/// A base image is pulled once for the server, by the registry's word for it alone. The image is all buildah is told: how
/// often to ask a registry that hung up is its own to say (1.33.7 takes a `--retry 0` for no number at all).
#[test]
fn marks_a_base_image_it_pulled_and_leaves_one_it_could_not_to_the_build() {
    let own =
        Own::wrapped("bases", "case \"$*\" in --root*' pull ghcr.io/'*) exit $(cat \"${0%/*}/pull\");; esac");
    let answer = |status: &str| std::fs::write(own.programs().join("pull"), status).unwrap();
    let (log, store) = (own.dir.path().join("log"), own.store(SHOP));
    let pull = |store: &Store| {
        own.buildah
            .pull(store, "ghcr.io/acme/base:1", &Limit::from_now(Duration::from_secs(60)), &log)
            .unwrap();
    };
    answer("1");
    pull(&store);
    assert!(store.bases().is_empty());
    own.buildah.prune_unused();
    assert!(own.buildah.stores.bases().is_empty(), "nothing stays for a name no image was pulled by");
    answer("0");
    pull(&store);
    let base = own.data().join("image-builds/base/ghcr~io+acme+base=1");
    assert!(base.join("pulled").exists());
    assert_eq!(store.bases().iter().map(Store::dir).collect::<Vec<_>>(), [base]);
    let lines = std::fs::read_to_string(&log).unwrap();
    let previews = own.store(ImageCache::Project("prj_shop", CacheKind::Previews));
    pull(&store);
    pull(&previews);
    assert_eq!(previews.bases().len(), 1);
    assert_eq!(std::fs::read_to_string(&log).unwrap(), lines, "not asked for again, by any");
    assert_eq!(lines.matches("$ buildah pull ghcr.io/acme/base:1").count(), 2, "{lines}");
}

/// The time a base image takes is the build's: when it runs out there, what buildah had said of the image is told. It
/// runs out once that is printed: on a busy machine, what goes before buildah takes any number of seconds (#836).
#[test]
fn a_build_whose_base_image_took_all_its_time_says_what_was_printed_of_it() {
    let hangs = "case \"$*\" in --root*' pull '*) echo \"Trying to pull $6\"; exec sleep 60;; esac";
    let own = Own::wrapped("pull-hangs", hangs);
    let checkout = own.checkout("shop", &[("Dockerfile", "FROM ghcr.io/acme/base:1\n")]);
    let said = "Trying to pull ghcr.io/acme/base:1".to_owned();
    let limit = With { timeout: Duration::from_secs(3), over_at: Some(&said), ..With::default() };
    let built = own.build_as(&checkout, limit);
    assert_eq!(built.config, Err(ImageBuildError::TimedOut { seconds: 3, said }), "{}", built.log);
    assert!(!built.log.contains("$ buildah build"), "{}", built.log);
}
