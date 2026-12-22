//! What these tests build with: buildah as the adapter runs it, over a data folder of each test's own, and a base image
//! made of this machine's own shell, so no test needs a registry.

use std::collections::BTreeSet;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use weft_domain::ImageConfig;
use weft_domain::build_cache::{CacheKind, ImageCache};
use weft_ports::{ImageBuild, ImageBuildError, ImageBuilder};
use weft_testkit::TempDir;

use super::Buildah;
use super::store::Store;

/// The production of the project most of these tests build.
pub(crate) const SHOP: ImageCache<'static> = ImageCache::Project("prj_shop", CacheKind::Production);

/// bash as an image's `sh`, with `sleep` and `setsid`, and the libraries they load, in the folder `$1`.
const SHELL: &str = r#"set -eu; mkdir -p "$1/bin"
for program in bash:sh sleep:sleep setsid:setsid; do
  from=$(command -v "${program%:*}"); cp -L "$from" "$1/bin/${program#*:}"
  for library in $(ldd "$from" | grep -o '/[^ ]*'); do
    mkdir -p "$1$(dirname "$library")"; cp -L "$library" "$1$library"
  done
done"#;

/// A builder with a data folder of its own, which goes with it.
pub(crate) struct Own {
    pub(crate) dir: TempDir,
    pub(crate) buildah: Buildah,
}

/// How a build differs from the shop's production, built from its `Dockerfile`.
#[derive(Clone, Copy)]
pub(crate) struct With<'a> {
    pub(crate) dockerfile: &'a str,
    pub(crate) cache: ImageCache<'a>,
    pub(crate) args: &'a [(String, String)],
    pub(crate) timeout: Duration,
    pub(crate) rootfs: Option<&'a Path>,
}

impl Default for With<'_> {
    fn default() -> Self {
        Self {
            dockerfile: "Dockerfile",
            cache: SHOP,
            args: &[],
            timeout: Duration::from_secs(120),
            rootfs: None,
        }
    }
}

/// How one build went, with what it printed.
#[derive(Debug)]
pub(crate) struct Built {
    pub(crate) config: Result<ImageConfig, ImageBuildError>,
    pub(crate) log: String,
    pub(crate) rootfs: PathBuf,
}

impl Built {
    pub(crate) fn file(&self, path: &str) -> String {
        std::fs::read_to_string(self.rootfs.join(path))
            .unwrap_or_else(|e| panic!("{path}: {e}\n{}", self.log))
    }
}

impl Own {
    pub(crate) fn new(what: &str) -> Self {
        let own = Self::with_program(what, |_| PathBuf::from("buildah"));
        assert!(own.buildah.available(), "these tests need buildah: `apt install buildah` (decision 0077)");
        own
    }

    /// With the program `program` makes, given the test's folder, in buildah's place.
    pub(crate) fn with_program(what: &str, program: impl Fn(&Path) -> PathBuf) -> Self {
        let dir = TempDir::new(&format!("buildah-{what}"));
        let data = dir.path().join("data");
        std::fs::create_dir(&data).unwrap();
        Self { buildah: Buildah::with_program(program(dir.path()), &data), dir }
    }

    /// With a wrapper that runs `first`, shell, and then buildah as it was asked to.
    pub(crate) fn wrapped(what: &str, first: &str) -> Self {
        let real = Command::new("sh").args(["-c", "command -v buildah"]).output().unwrap().stdout;
        let real = String::from_utf8(real).unwrap();
        Self::with_program(what, |dir| {
            script(&dir.join("buildah"), &format!("{first}\nexec {} \"$@\"\n", real.trim()))
        })
    }

    pub(crate) fn data(&self) -> PathBuf {
        self.dir.path().join("data")
    }

    pub(crate) fn store(&self, cache: ImageCache<'_>) -> Store {
        self.buildah.stores.of(&cache.folder().unwrap()).unwrap()
    }

    /// Puts `localhost/base`, which has a shell, among the images every build may start from.
    pub(crate) fn with_base(self) -> Self {
        let context = self.data().join("shell");
        let shell = Command::new("sh").args(["-c", SHELL, "sh"]).arg(context.join("root")).output().unwrap();
        assert!(shell.status.success(), "{}", String::from_utf8_lossy(&shell.stderr));
        std::fs::write(context.join("Dockerfile"), "FROM scratch\nCOPY root /\n").unwrap();
        let base = self.buildah.stores.base().unwrap();
        let made = self
            .buildah
            .command(&base)
            .args(["build", "--quiet", "--tag", "localhost/base"])
            .arg(&context)
            .output()
            .unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
        self
    }

    /// What buildah prints when it is run on `cache`'s store with `args`.
    pub(crate) fn run(&self, cache: ImageCache<'_>, args: &[&str]) -> String {
        let out = self.buildah.command(&self.store(cache)).args(args).output().unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// The folder `name` of the data folder, holding `files`: a checkout to build.
    pub(crate) fn checkout(&self, name: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = self.data().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        for (path, text) in files {
            std::fs::write(dir.join(path), text).unwrap();
        }
        dir
    }

    pub(crate) fn build_as(&self, checkout: &Path, with: With<'_>) -> Built {
        let out = TempDir::new("buildah-out");
        let log = out.path().join("build.log");
        let rootfs = with.rootfs.map_or_else(|| checkout.with_extension("rootfs"), Path::to_owned);
        let _ = weft_folders::remove(&rootfs);
        let config = self.buildah.build(&ImageBuild {
            context: checkout,
            dockerfile: with.dockerfile,
            tag: "localhost/weft-prj_shop",
            cache: with.cache,
            args: with.args,
            rootfs: &rootfs,
            timeout: with.timeout,
            output: Some(&log),
        });
        Built { config, log: std::fs::read_to_string(&log).unwrap_or_default(), rootfs }
    }

    pub(crate) fn build(&self, checkout: &Path) -> Built {
        self.build_as(checkout, With::default())
    }
}

impl Buildah {
    /// Brings in `image` alone.
    pub(crate) fn pull(&self, image: &str, timeout: Duration, log: &Path) -> Result<(), ImageBuildError> {
        self.bring_in(&BTreeSet::from([image.to_owned()]), &|| timeout, log).map(drop)
    }
}

impl ImageBuilder for Own {
    fn build(&self, build: &ImageBuild<'_>) -> Result<ImageConfig, ImageBuildError> {
        self.buildah.build(build)
    }

    fn make_room(&self, enough: &dyn Fn() -> bool) -> bool {
        self.buildah.make_room(enough)
    }
}

/// Makes `path` a shell script of `lines`, to be run in a program's place.
pub(crate) fn script(path: &Path, lines: &str) -> PathBuf {
    std::fs::write(path, format!("#!/bin/sh\n{lines}")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path.to_owned()
}
