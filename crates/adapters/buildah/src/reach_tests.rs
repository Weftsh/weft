//! What a step finds that is given more than its cache mount: buildah joins what a mount asks for to a folder of its own
//! as it stands, and mounts whatever that comes to, so a step may come by all that buildah itself sees. Ubuntu 26.04's
//! (1.42) keeps most of them to its own folders, or refuses them; 24.04's (1.33) does not.

use std::path::Path;

use weft_domain::build_cache::{CacheKind, ImageCache};

use super::testing::{Built, Own, SHOP, With};

/// Mounts that ask for more than a folder of the build's: up from it, from the top, and by a link a step before made.
const MOUNTS: [&str; 7] = [
    "type=cache,id=../../../../../../../../../../../..",
    "type=cache,id=/../../../../../../../../../../../..",
    "type=cache,id=a/top",
    "type=cache,id=/",
    "type=cache,from=before,source=/top",
    "type=cache,from=before,source=../../../../../../../../../../../..",
    "type=bind,from=before,source=/top,rw",
];

/// One buildah may refuse: 1.42 reads all it leads to first, which its user may not.
const REFUSABLE: [&str; 1] = ["type=bind,source=../../../../../../../../../../../..,rw"];

/// A Dockerfile that runs `step` for each `$s` of `/s0`, `/s1` and on, where `mounts` are.
fn with_each_mount(mounts: &[&str], step: &str) -> String {
    let mounts = mounts.iter().enumerate().map(|(at, mount)| format!("--mount={mount},target=/s{at} "));
    let mounts: String = mounts.collect();
    format!(
        "FROM localhost/base AS before\n\
         RUN --mount=type=cache,id=a,target=/a ln -s / /a/top; ln -s / /top\n\
         FROM localhost/base\n\
         RUN {mounts} for s in /s?; do {step}; done; echo >>/found; echo \"$(</proc/self/mountinfo)\" >/mounts\n"
    )
}

const PREVIEWS: ImageCache<'static> = ImageCache::Project("prj_shop", CacheKind::Previews);

/// Adds to `/found` each of `files` it finds, and tries to leave one of its own beside it.
fn looking_for(files: &[&Path]) -> String {
    let look = |file: &&Path| {
        let (file, beside) = (file.display(), file.with_file_name("left"));
        format!("[ ! -e $s{file} ] || echo $s{file} >>/found; echo 2>/dev/null >$s{}", beside.display())
    };
    files.iter().map(look).collect::<Vec<_>>().join("; ")
}

/// A base image is every project's, and what production is made from.
#[test]
fn no_step_changes_a_base_image_another_projects_build_starts_from() {
    let own = Own::new("reach-base").with_base();
    let base = own.data().join("image-builds/base/localhost+base/store");
    let step =
        format!("for layer in $s{}/overlay/*/diff; do echo 2>/dev/null >$layer/left; done", base.display());
    let other = ImageCache::Project("prj_other", CacheKind::Previews);
    let theirs = |mounts: &[&str]| {
        let checkout = own.checkout("theirs", &[("Dockerfile", &with_each_mount(mounts, &step))]);
        own.build_as(&checkout, With { cache: other, ..With::default() }).config
    };
    theirs(&MOUNTS).unwrap();
    let _refused_or_not = theirs(&REFUSABLE);
    let ours = own.checkout("ours", &[("Dockerfile", "FROM localhost/base\nCOPY Dockerfile /\n")]);
    let built = own.build(&ours);
    assert!(built.rootfs.join("Dockerfile").exists(), "{built:?}");
    assert!(!built.rootfs.join("left").exists(), "another project's step is in this one's image");
}

/// A preview's step finds nothing of its own project's production either, nor of what else is on the server.
#[test]
fn a_step_finds_nothing_of_another_build_or_of_the_server_and_changes_only_what_is_its_own() {
    let own = Own::new("reach").with_base();
    let production = own.store(SHOP);
    let another = weft_os::PrivateDir::in_folder(Path::new("/tmp"), "weft-buildah").unwrap();
    let files = [
        production.root().join("theirs"),
        production.tmp().join("theirs"),
        own.data().join("agent-key"),
        own.dir.path().join("elsewhere"),
        another.join("args"),
    ];
    files.iter().for_each(|file| std::fs::write(file, "s3cr3t").unwrap());
    let step = looking_for(&files.each_ref().map(|file| file.as_path()));
    let build = |mounts: &[&str]| {
        let checkout = own.checkout("shop", &[("Dockerfile", &with_each_mount(mounts, &step))]);
        (own.build_as(&checkout, With { cache: PREVIEWS, ..With::default() }), checkout)
    };
    let (built, checkout) = build(&MOUNTS);
    let mounts = built.file("mounts");
    // A cache mount that asks for more leads out of buildah's folder of them, or stays in it.
    let first = mounts.lines().find(|line| line.contains(" /s0 ")).unwrap();
    assert!(first.contains("/buildah-cache-") || mounts.contains(" /s0/usr ro"), "which is it? {mounts}");
    finds_nothing(&own, &built, &checkout);
    let (built, checkout) = build(&REFUSABLE);
    if built.config.is_ok() {
        finds_nothing(&own, &built, &checkout);
    }
    assert!(files.iter().all(|file| !file.with_file_name("left").exists()), "left by a step");
}

/// The step that was looking found nothing, and may write only what is its own build's, of what buildah sees.
fn finds_nothing(own: &Own, built: &Built, checkout: &Path) {
    assert_eq!(built.file("found").trim(), "", "found by a step");
    let (data, previews) = (own.data(), own.store(PREVIEWS));
    let mine = [
        previews.root(),
        previews.tmp(),
        previews.dir().join("run"),
        checkout.to_path_buf(),
        data.join(".weft-image-out-"),
    ];
    let mine: Vec<String> = mine.iter().map(|path| path.display().to_string()).collect();
    let its_own = |at: &str| {
        let kernels = ["/dev", "/proc", "/sys/fs/cgroup"].iter().any(|kernel| at.starts_with(kernel));
        at.is_empty() || (kernels && at != "/proc/sys") || mine.iter().any(|path| at.starts_with(path))
    };
    let mounts = built.file("mounts");
    let writable = mounts.lines().filter_map(|line| {
        let mut fields = line.split(' ').skip(4);
        let (at, options) = (fields.next()?.strip_prefix("/s")?, fields.next()?);
        let at = at.strip_prefix(|first: char| first.is_ascii_digit())?;
        (options.split(',').any(|option| option == "rw") && !its_own(at)).then_some(at)
    });
    assert_eq!(writable.collect::<Vec<_>>(), Vec::<&str>::new(), "a step may write there");
}
