//! An image builder that runs nothing: it reads the Dockerfile's last stage, copies what its `COPY` and `ADD`
//! lines name from the context into the image's filesystem, and says how the image runs from its `CMD`,
//! `ENTRYPOINT`, `ENV`, `WORKDIR` and `EXPOSE`. `FROM` adds no base image and `RUN` runs nothing, so an image it
//! builds holds only the project's own files: enough for an app run as a plain process (decision 0077).
//!
//! When the caller's rootfs would sit inside the context, the copy goes to a sibling staging folder first (as
//! buildah does): a Dockerfile that `COPY . .` never sees `.weft-image` appear in the context mid-build.

use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

use weft_domain::ImageConfig;
use weft_ports::{ImageBuild, ImageBuildError, ImageBuilder};

#[derive(Debug, Clone, Copy, Default)]
pub struct FakeImageBuilder;

impl ImageBuilder for FakeImageBuilder {
    fn build(&self, build: &ImageBuild<'_>) -> Result<ImageConfig, ImageBuildError> {
        let staged = Staged::prepare(build.context, build.rootfs)?;
        let rootfs = staged.path().to_path_buf();
        let config = {
            let build = ImageBuild { rootfs: &rootfs, ..*build };
            let text = std::fs::read_to_string(build.context.join(build.dockerfile))
                .map_err(|e| ImageBuildError::Failed(format!("{}: {e}", build.dockerfile)))?;
            let lines = instructions(&text);
            let stage = lines.iter().rposition(|(word, _)| word == "FROM").unwrap_or_default();
            let total = lines.len();
            let mut image =
                Image { args: BTreeMap::new(), given: build.args, config: ImageConfig::default() };
            for (step, (word, rest)) in lines.iter().enumerate() {
                log(build.output, &format!("STEP {}/{total}: {word} {rest}", step + 1))?;
                if step >= stage {
                    image.apply(word, rest, &build)?;
                } else if word == "ARG" {
                    image.declare(rest);
                }
            }
            image.config.exposed_ports.sort_unstable();
            image.config
        };
        staged.install()?;
        Ok(config)
    }
}

/// Export destination outside the context when the caller's rootfs would sit inside it.
struct Staged {
    export: PathBuf,
    final_rootfs: Option<PathBuf>,
    staging_dir: Option<PathBuf>,
}

impl Staged {
    fn prepare(context: &Path, rootfs: &Path) -> Result<Self, ImageBuildError> {
        if !rootfs.starts_with(context) {
            return Ok(Self { export: rootfs.to_path_buf(), final_rootfs: None, staging_dir: None });
        }
        let name = format!(
            ".weft-image-out-fake-{}-{}",
            context.file_name().and_then(|n| n.to_str()).unwrap_or("ctx"),
            std::process::id()
        );
        let staging_dir = context
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map_or_else(|| std::env::temp_dir().join(&name), |parent| parent.join(&name));
        let export = staging_dir.join("rootfs");
        std::fs::create_dir_all(&export)
            .map_err(|e| ImageBuildError::Unavailable(format!("{}: {e}", export.display())))?;
        Ok(Self { export, final_rootfs: Some(rootfs.to_path_buf()), staging_dir: Some(staging_dir) })
    }

    fn path(&self) -> &Path {
        &self.export
    }

    fn install(mut self) -> Result<(), ImageBuildError> {
        let Some(final_rootfs) = self.final_rootfs.take() else {
            self.staging_dir = None;
            return Ok(());
        };
        if let Some(parent) = final_rootfs.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| ImageBuildError::Unavailable(format!("{}: {e}", parent.display())))?;
        }
        let _ = std::fs::remove_dir_all(&final_rootfs);
        match std::fs::rename(&self.export, &final_rootfs) {
            Ok(()) => {
                if let Some(dir) = self.staging_dir.take() {
                    let _ = std::fs::remove_dir_all(dir);
                }
                Ok(())
            }
            Err(e) => Err(ImageBuildError::Unavailable(format!("{}: {e}", final_rootfs.display()))),
        }
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        if let Some(dir) = self.staging_dir.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

struct Image<'a> {
    /// The build arguments the stage declared, with the value each was given.
    args: BTreeMap<String, String>,
    given: &'a [(String, String)],
    config: ImageConfig,
}

impl Image<'_> {
    fn apply(&mut self, word: &str, rest: &str, build: &ImageBuild<'_>) -> Result<(), ImageBuildError> {
        match word {
            "ARG" => self.declare(rest),
            "ENV" => {
                for (key, value) in pairs(rest) {
                    let value = self.expand(&value);
                    self.config.env.retain(|(k, _)| *k != key);
                    self.config.env.push((key, value));
                }
            }
            "WORKDIR" => self.config.working_dir = Some(self.expand(rest)),
            "CMD" => self.config.cmd = command(rest),
            "ENTRYPOINT" => self.config.entrypoint = command(rest),
            "EXPOSE" => self.config.exposed_ports.extend(ImageConfig::tcp_ports(rest.split_whitespace())),
            "COPY" | "ADD" => self.copy(rest, build)?,
            _ => {}
        }
        Ok(())
    }

    fn declare(&mut self, rest: &str) {
        let (name, default) = rest.split_once('=').unwrap_or((rest, ""));
        let given = self.given.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());
        self.args.insert(name.trim().to_owned(), given.unwrap_or_else(|| default.to_owned()));
    }

    /// `$NAME` and `${NAME}` replaced by the declared argument or the image's variable.
    fn expand(&self, text: &str) -> String {
        let mut out = text.to_owned();
        let known = self.args.iter().chain(self.config.env.iter().map(|(k, v)| (k, v)));
        for (key, value) in known {
            out = out.replace(&format!("${{{key}}}"), value).replace(&format!("${key}"), value);
        }
        out
    }

    fn copy(&self, rest: &str, build: &ImageBuild<'_>) -> Result<(), ImageBuildError> {
        let words: Vec<&str> = rest.split_whitespace().filter(|w| !w.starts_with("--")).collect();
        let Some((dest, sources)) = words.split_last() else { return Ok(()) };
        // A whole-context COPY must not see Weft's export folder (prettier/eslint/tsc would fail on it).
        if sources.iter().any(|s| *s == "." || *s == "./") && build.context.join(".weft-image").exists() {
            return Err(ImageBuildError::Failed("COPY . . saw .weft-image in the build context".to_owned()));
        }
        let dest = self.expand(dest);
        let base =
            if dest.starts_with('/') { PathBuf::new() } else { PathBuf::from(self.config.working_dir()) };
        let target = build.rootfs.join(base.join(&dest).strip_prefix("/").unwrap_or(&base.join(&dest)));
        for source in sources {
            let from = build.context.join(source);
            let into_dir = sources.len() > 1 || dest.ends_with('/') || from.is_dir();
            let to = if into_dir && from.is_file() { target.join(file_name(source)) } else { target.clone() };
            copy_tree(&from, &to).map_err(|e| ImageBuildError::Failed(format!("COPY {source}: {e}")))?;
        }
        Ok(())
    }
}

fn file_name(source: &str) -> &str {
    source.rsplit('/').next().unwrap_or(source)
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.is_dir() {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            copy_tree(&entry.path(), &to.join(entry.file_name()))?;
        }
        return Ok(());
    }
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(from, to).map(|_| ())
}

/// Each instruction as its upper-cased word and the rest, continued lines joined and comments left out.
fn instructions(text: &str) -> Vec<(String, String)> {
    let mut joined = Vec::new();
    let mut current = String::new();
    for line in text.lines().map(str::trim).filter(|l| !l.starts_with('#')) {
        match line.strip_suffix('\\') {
            Some(start) => current.push_str(start),
            None => {
                current.push_str(line);
                joined.push(std::mem::take(&mut current));
            }
        }
    }
    joined
        .into_iter()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let (word, rest) = line.trim().split_once(char::is_whitespace).unwrap_or((line.trim(), ""));
            (word.to_ascii_uppercase(), rest.trim().to_owned())
        })
        .collect()
}

/// `KEY=value KEY2="two words"`, or the old `KEY value` form.
fn pairs(rest: &str) -> Vec<(String, String)> {
    if !rest.split_whitespace().next().is_some_and(|w| w.contains('=')) {
        let (key, value) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        return vec![(key.to_owned(), value.trim().to_owned())];
    }
    rest.split_whitespace()
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (k.to_owned(), v.trim_matches('"').to_owned()))
        .collect()
}

/// A JSON array (`["node", "server.js"]`), or the shell form, which runs in `/bin/sh -c`.
fn command(rest: &str) -> Vec<String> {
    match serde_json::from_str::<Vec<String>>(rest) {
        Ok(words) => words,
        Err(_) => vec!["/bin/sh".to_owned(), "-c".to_owned(), rest.to_owned()],
    }
}

fn log(output: Option<&Path>, line: &str) -> Result<(), ImageBuildError> {
    let Some(path) = output else { return Ok(()) };
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut file| writeln!(file, "{line}"))
        .map_err(|e| ImageBuildError::Unavailable(format!("the build's log: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::image_builder_contract!(FakeImageBuilder);

    #[test]
    fn copies_the_whole_context_into_the_working_directory() {
        let context = weft_testkit::TempDir::new("fake-image");
        std::fs::write(
            context.path().join("Dockerfile"),
            "FROM node:22\nWORKDIR /app\nCOPY . .\nCMD node server.js",
        )
        .unwrap();
        std::fs::write(context.path().join("server.js"), "// the app").unwrap();
        let rootfs = weft_testkit::TempDir::new("fake-rootfs");
        let build = ImageBuild {
            context: context.path(),
            dockerfile: "Dockerfile",
            tag: "t",
            args: &[],
            rootfs: rootfs.path(),
            timeout: std::time::Duration::from_secs(5),
            output: None,
        };
        let config = FakeImageBuilder.build(&build).unwrap();
        assert!(rootfs.path().join("app/server.js").is_file());
        assert_eq!(config.args(), ["/bin/sh", "-c", "node server.js"]);
    }

    #[test]
    fn keeps_weft_image_out_of_the_context_while_copying_dot() {
        let dir = weft_testkit::TempDir::new("fake-no-weft-image");
        let context = dir.path().join("checkout");
        std::fs::create_dir_all(&context).unwrap();
        std::fs::write(
            context.join("Dockerfile"),
            "FROM scratch\nWORKDIR /app\nCOPY . .\nCMD [\"/app/run\"]\n",
        )
        .unwrap();
        std::fs::write(context.join("run"), "#!/bin/sh\n").unwrap();
        // The revision layout: rootfs inside the context path. Staging must keep COPY from seeing it.
        let rootfs = context.join(".weft-image/rootfs");
        let build = ImageBuild {
            context: &context,
            dockerfile: "Dockerfile",
            tag: "t",
            args: &[],
            rootfs: &rootfs,
            timeout: std::time::Duration::from_secs(5),
            output: None,
        };
        assert!(build.rootfs.starts_with(build.context));
        let config = FakeImageBuilder.build(&build).unwrap();
        assert!(rootfs.join("app/run").is_file(), "filesystem lands at the revision path after the build");
        assert_eq!(config.args(), ["/app/run"]);
        assert!(!rootfs.join("app/.weft-image").exists(), "COPY . . must not have packed .weft-image");
    }
}
