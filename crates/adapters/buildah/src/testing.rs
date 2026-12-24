//! What these tests build with: buildah as the adapter runs it, over a data folder of each test's own, and a base image
//! made of this machine's own shell, so no test needs a registry.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use weft_domain::ImageConfig;
use weft_domain::build_cache::{CacheKind, ImageCache};
use weft_ports::{ImageBuild, ImageBuildError, ImageBuilder, LARGEST_REPO_FILE};
use weft_testkit::TempDir;

use super::Buildah;
use super::run::Limit;
use super::store::Store;
use super::wall::Behind;

/// What the image with a shell is called in the tests' Dockerfiles.
const BASE: &str = "localhost/base";

/// The production of the project most of these tests build.
pub(crate) const SHOP: ImageCache<'static> = ImageCache::Project("prj_shop", CacheKind::Production);

/// bash as an image's `sh`, with `sleep`, `setsid` and `ln`, and the libraries they load, in the folder `$1`.
const SHELL: &str = r#"set -eu; mkdir -p "$1/bin"
for program in bash:sh sleep:sleep setsid:setsid ln:ln; do
  from=$(command -v "${program%:*}"); cp -L "$from" "$1/bin/${program#*:}"
  for library in $(ldd "$from" | grep -o '/[^ ]*'); do
    mkdir -p "$1$(dirname "$library")"; cp -L "$library" "$1$library"
  done
done"#;

/// Plays the registries in buildah's place, behind the wall: a name buildah finds among the images it has is answered as
/// buildah does, and any other is an image of the folder `registry`, by its full name. A build asks none at all. A run
/// that starts otherwise raises the wall.
const REGISTRIES: &str = r#"case "$*" in
--root*' pull '*)
  for image; do :; done
  buildah "$1" "$2" "$3" "$4" pull --policy never "$image" && exit
  case "$image" in *.*/*) ;; *) image="docker.io/library/$image";; esac
  exec buildah "$1" "$2" "$3" "$4" build --quiet --tag "$image" "${0%/*}/registry/$image";;
--root*' build '*) for arg; do shift; [ "$arg" != --pull=false ] || arg=--pull=never; set -- "$@" "$arg"; done;;
esac"#;

/// A builder with a data folder of its own, which goes with it.
pub(crate) struct Own {
    pub(crate) dir: TempDir,
    pub(crate) buildah: Buildah,
    data: PathBuf,
    /// The store of `localhost/base`, where the test has one.
    base: Option<Store>,
}

/// How a build differs from the shop's production, built from its `Dockerfile`.
#[derive(Clone, Copy)]
pub(crate) struct With<'a> {
    pub(crate) dockerfile: &'a str,
    pub(crate) cache: ImageCache<'a>,
    pub(crate) args: &'a [(String, String)],
    pub(crate) timeout: Duration,
    /// What the log holds once the timeout is over: it runs out as soon as this is printed, and never before.
    pub(crate) over_at: Option<&'a str>,
    pub(crate) rootfs: Option<&'a Path>,
}

impl Default for With<'_> {
    fn default() -> Self {
        Self {
            dockerfile: "Dockerfile",
            cache: SHOP,
            args: &[],
            timeout: Duration::from_secs(120),
            over_at: None,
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
        std::fs::File::open(self.rootfs.join(path))
            .and_then(|file| weft_folders::read_to(file, LARGEST_REPO_FILE))
            .map(|bytes| String::from_utf8(bytes).unwrap())
            .unwrap_or_else(|e| panic!("{path}: {e}\n{:?}\n{}", self.config, self.log))
    }
}

impl Own {
    pub(crate) fn new(what: &str) -> Self {
        let own = Self::with_program(what, |_| PathBuf::from("buildah"));
        assert!(own.buildah.available(), "these tests need buildah: `apt install buildah` (decision 0077)");
        own
    }

    /// With the program `program` makes, given a folder for it, in buildah's place.
    pub(crate) fn with_program(what: &str, program: impl Fn(&Path) -> PathBuf) -> Self {
        let dir = TempDir::new(&format!("buildah-{what}"));
        let data = dir.path().join("data");
        std::fs::create_dir(&data).unwrap();
        let programs = dir.path().join("bin");
        std::fs::create_dir(&programs).unwrap();
        Self { buildah: Buildah::with_program(program(&programs), &data), dir, data, base: None }
    }

    /// With a wrapper that runs `first`, shell, and then buildah as it was asked to.
    pub(crate) fn wrapped(what: &str, first: &str) -> Self {
        let real = Command::new("sh").args(["-c", "command -v buildah"]).output().unwrap().stdout;
        let real = String::from_utf8(real).unwrap();
        Self::with_program(what, |dir| {
            script(&dir.join("buildah"), &format!("{first}\nexec {} \"$@\"\n", real.trim()))
        })
    }

    /// With registries that hold `images`, by their full names: in each a file `who` that says that name.
    pub(crate) fn with_registries(what: &str, images: &[&str]) -> Self {
        let own = Self::wrapped(what, REGISTRIES);
        for image in images {
            let context = own.programs().join("registry").join(image);
            std::fs::create_dir_all(&context).unwrap();
            std::fs::write(context.join("who"), image).unwrap();
            std::fs::write(context.join("Dockerfile"), "FROM scratch\nCOPY who /who\n").unwrap();
        }
        own
    }

    /// With the data folder `data`, which is there.
    pub(crate) fn over(mut self, data: PathBuf) -> Self {
        self.buildah = Buildah::with_program(self.buildah.program, &data);
        Self { data, ..self }
    }

    /// Where the program in buildah's place is, with what it reads.
    pub(crate) fn programs(&self) -> PathBuf {
        self.dir.path().join("bin")
    }

    pub(crate) fn data(&self) -> PathBuf {
        self.data.clone()
    }

    /// `cache`'s store, which reads `localhost/base` where there is one: no registry has it, so no build pulls it.
    pub(crate) fn store(&self, cache: ImageCache<'_>) -> Store {
        let store = self.buildah.stores.of(&cache.folder().unwrap()).unwrap();
        self.base.iter().for_each(|base| store.starts_from(base, &base.building().unwrap()).unwrap());
        store
    }

    /// Has every build here start from `localhost/base`, which has a shell, if its Dockerfile says so.
    pub(crate) fn with_base(mut self) -> Self {
        let context = self.data().join("shell");
        let shell = Command::new("sh").args(["-c", SHELL, "sh"]).arg(context.join("root")).output().unwrap();
        assert!(shell.status.success(), "{}", String::from_utf8_lossy(&shell.stderr));
        std::fs::write(context.join("Dockerfile"), "FROM scratch\nCOPY root /\n").unwrap();
        let base = self.buildah.stores.base(BASE).unwrap();
        let (program, entry) = Behind::entry(super::is_root(), &self.buildah.program);
        let made = super::command_for(program)
            .args(entry)
            .arg(&self.buildah.program)
            .args(base.args())
            .args(["build", "--quiet", "--tag", BASE])
            .arg(&context)
            .output()
            .unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
        std::fs::write(base.pulled(), "").unwrap();
        self.base = Some(base);
        self
    }

    /// What buildah prints when it is run on `cache`'s store with `args`.
    pub(crate) fn run(&self, cache: ImageCache<'_>, args: &[&str]) -> String {
        self.buildah.ask(&self.store(cache), args).unwrap().1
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
        self.store(with.cache);
        let build = ImageBuild {
            context: checkout,
            dockerfile: with.dockerfile,
            tag: "localhost/weft-prj_shop",
            cache: with.cache,
            args: with.args,
            rootfs: &rootfs,
            timeout: with.timeout,
            output: Some(&log),
        };
        let config = match with.over_at.map(str::to_owned) {
            // Every other build goes through `ImageBuilder::build`, so that tests hold the limit it makes.
            Some(last) => {
                let (whole, log) = (with.timeout, log.clone());
                let printed = move || std::fs::read_to_string(&log).is_ok_and(|text| text.contains(&last));
                let spent = Box::new(move || if printed() { whole } else { Duration::ZERO });
                self.buildah.build_within(&build, &Limit { whole, spent })
            }
            None => self.buildah.build(&build),
        };
        Built { config, log: std::fs::read_to_string(&log).unwrap_or_default(), rootfs }
    }

    pub(crate) fn build(&self, checkout: &Path) -> Built {
        self.build_as(checkout, With::default())
    }
}

impl ImageBuilder for Own {
    fn build(&self, build: &ImageBuild<'_>) -> Result<ImageConfig, ImageBuildError> {
        self.buildah.build(build)
    }
}

/// Makes `path` a shell script of `lines`, to be run in a program's place.
pub(crate) fn script(path: &Path, lines: &str) -> PathBuf {
    std::fs::write(path, format!("#!/bin/sh\n{lines}")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path.to_owned()
}
