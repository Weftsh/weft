//! A Dockerfile (decision 0077): the app is the image it builds, and the image says how it runs, so the spec
//! names the file and nothing else. The file is read only far enough to be sure it is one: every instruction is
//! one Docker knows, the first (after `ARG`s) is `FROM`, and what Weft does not apply is a warning. buildah reads
//! it for real when the image is built.

use weft_domain::{ConfigKind, DeploySpec};
use weft_ports::{ConfigError, ConfigSource, RepoFiles};

const FILE: &str = "Dockerfile";

/// Every instruction a Dockerfile may hold.
const INSTRUCTIONS: [&str; 18] = [
    "FROM",
    "RUN",
    "CMD",
    "LABEL",
    "MAINTAINER",
    "EXPOSE",
    "ENV",
    "ADD",
    "COPY",
    "ENTRYPOINT",
    "VOLUME",
    "USER",
    "WORKDIR",
    "ARG",
    "ONBUILD",
    "STOPSIGNAL",
    "HEALTHCHECK",
    "SHELL",
];

#[derive(Debug, Clone, Copy, Default)]
pub struct Dockerfile;

impl ConfigSource for Dockerfile {
    fn kind(&self) -> ConfigKind {
        ConfigKind::Dockerfile
    }

    fn load(&self, files: &dyn RepoFiles) -> Result<Option<DeploySpec>, ConfigError> {
        self.load_at(FILE, files)
    }

    fn load_at(&self, path: &str, files: &dyn RepoFiles) -> Result<Option<DeploySpec>, ConfigError> {
        let Some(bytes) = files.read(path) else { return Ok(None) };
        let text = String::from_utf8(bytes).map_err(|_| invalid(path, 0, "is not UTF-8 text"))?;
        if text.contains('\0') {
            return Err(invalid(path, 0, "is not text"));
        }
        let instructions = instructions(path, &text)?;
        match instructions.iter().find(|i| i.name != "ARG") {
            Some(first) if first.name == "FROM" => {}
            Some(first) => return Err(invalid(path, first.line, "must start with FROM (after any ARG)")),
            None => return Err(invalid(path, 0, "has no FROM: it builds no image")),
        }
        let mut spec = DeploySpec::empty(ConfigKind::Dockerfile);
        spec.build.dockerfile = Some(path.to_owned());
        warn_unapplied(path, &mut spec, &instructions);
        Ok(Some(spec))
    }
}

/// One instruction: its name, upper-cased, and the line it starts on.
#[derive(Debug, PartialEq, Eq)]
struct Instruction {
    name: String,
    line: usize,
}

/// Each instruction of the file: comments, blank lines and parser directives left out, a line ending in `\`
/// joined to the next, and a heredoc's body (`RUN <<EOF` to `EOF`) taken as part of its instruction.
fn instructions(file: &str, text: &str) -> Result<Vec<Instruction>, ConfigError> {
    let mut found = Vec::new();
    let mut continued = false;
    let mut heredoc: Option<String> = None;
    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if let Some(end) = &heredoc {
            if line == end {
                heredoc = None;
            }
            continue;
        }
        if line.starts_with('#') || (line.is_empty() && !continued) {
            continue;
        }
        if !continued {
            let word = line.split_whitespace().next().unwrap_or_default().to_ascii_uppercase();
            if !INSTRUCTIONS.contains(&word.as_str()) {
                return Err(invalid(
                    file,
                    index + 1,
                    &format!("has `{word}`, which is not a Dockerfile instruction"),
                ));
            }
            found.push(Instruction { name: word, line: index + 1 });
        }
        heredoc = heredoc_end(line);
        continued = heredoc.is_none() && line.ends_with('\\');
    }
    Ok(found)
}

/// The word that ends a heredoc this line opens (`<<EOF`, `<<-EOF`, `<<"EOF"`), if it opens one.
fn heredoc_end(line: &str) -> Option<String> {
    let (_, after) = line.split_once("<<")?;
    let word = after.trim_start_matches('-').split_whitespace().next()?;
    let word = word.trim_matches(|c| c == '"' || c == '\'');
    (!word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).then(|| word.to_owned())
}

/// A warning for each instruction of the image's own stage (after its last `FROM`) that Weft does not apply.
fn warn_unapplied(file: &str, spec: &mut DeploySpec, instructions: &[Instruction]) {
    let last_stage = instructions.iter().rposition(|i| i.name == "FROM").unwrap_or_default();
    for instruction in instructions.iter().skip(last_stage) {
        let message = match instruction.name.as_str() {
            "USER" => {
                "not switched to: the app runs as the container's root, which is this server's unprivileged \
                 weft user, and every file of the image is its own"
            }
            "HEALTHCHECK" => "not applied: Weft checks an image app by its port, as it checks every app",
            "VOLUME" => {
                "not mounted: the image's filesystem is the revision's own copy, kept while it runs, and is \
                 not kept across deploys"
            }
            _ => continue,
        };
        spec.warn(file, &format!("{} (line {})", instruction.name, instruction.line), message);
    }
}

fn invalid(file: &str, line: usize, problem: &str) -> ConfigError {
    let at = if line == 0 { String::new() } else { format!("line {line} ") };
    ConfigError::Invalid { file: file.to_owned(), message: format!("{at}{problem}") }
}

#[cfg(test)]
mod tests {
    use weft_adapter_fakes::MemoryFiles;

    use super::*;

    weft_testkit::config_source_contract!(
        Dockerfile,
        &[("Dockerfile", "FROM node:22\nCMD node server.js")],
        "Dockerfile"
    );

    fn load(text: &str) -> Result<Option<DeploySpec>, ConfigError> {
        Dockerfile.load(&MemoryFiles::new(&[("Dockerfile", text)]))
    }

    fn message(result: Result<Option<DeploySpec>, ConfigError>) -> String {
        match result {
            Err(ConfigError::Invalid { message, .. }) => message,
            other => panic!("not refused: {other:?}"),
        }
    }

    #[test]
    fn names_the_dockerfile_and_fills_in_nothing_else() {
        let spec =
            load("FROM node:22-alpine\nWORKDIR /app\nCOPY . .\nEXPOSE 3000\nCMD [\"node\", \"server.js\"]\n")
                .unwrap()
                .unwrap();
        assert_eq!(spec.build.dockerfile.as_deref(), Some("Dockerfile"));
        assert_eq!(spec.build.install_command, None);
        assert_eq!(spec.build.build_command, None);
        assert!(spec.services.is_empty(), "the image says how it runs, once it is built");
        assert!(spec.warnings.is_empty());
    }

    #[test]
    fn reads_comments_directives_continued_lines_heredocs_and_args_before_from() {
        let text = "# syntax=docker/dockerfile:1\n\
                    ARG NODE=22\n\
                    FROM node:${NODE} AS build\n\
                    RUN apt-get update && \\\n\
                    \x20   # a comment inside a continued line\n\
                    \x20   apt-get install -y curl\n\
                    RUN <<EOF\n\
                    echo not an instruction\n\
                    npm ci\n\
                    EOF\n\
                    from node:22-slim\n\
                    copy --from=build /app /app\n\
                    cmd node /app/server.js\n";
        let spec = load(text).unwrap().unwrap();
        assert_eq!(spec.source, ConfigKind::Dockerfile);
    }

    #[test]
    fn refuses_a_file_that_is_not_a_dockerfile_saying_where() {
        assert_eq!(
            message(load("FROM node:22\nnpm start\n")),
            "line 2 has `NPM`, which is not a Dockerfile instruction"
        );
        assert_eq!(
            message(load("RUN echo hi\nFROM node:22\n")),
            "line 1 must start with FROM (after any ARG)"
        );
        assert_eq!(message(load("# nothing\nARG X=1\n")), "has no FROM: it builds no image");
    }

    #[test]
    fn warns_of_what_weft_does_not_apply_in_the_images_own_stage() {
        let text = "FROM node:22 AS build\nUSER builder\nRUN make\n\
                    FROM node:22-slim\nUSER node\nVOLUME /data\nHEALTHCHECK CMD curl -f http://localhost/\nCMD node server.js\n";
        let spec = load(text).unwrap().unwrap();
        let keys: Vec<&str> = spec.warnings.iter().map(|w| w.key.as_str()).collect();
        assert_eq!(
            keys,
            ["USER (line 5)", "VOLUME (line 6)", "HEALTHCHECK (line 7)"],
            "not the build stage's USER"
        );
        assert!(spec.warnings.iter().all(|w| w.file == "Dockerfile"));
        assert!(spec.warnings[0].message.starts_with("not switched to"), "{:?}", spec.warnings[0]);
    }

    #[test]
    fn loads_a_dockerfile_at_a_custom_relative_path() {
        let files = MemoryFiles::new(&[(
            "ci_cd/Dockerfile",
            "FROM node:22-alpine\nUSER node\nCMD [\"node\", \"server.js\"]\n",
        )]);
        let spec = Dockerfile.load_at("ci_cd/Dockerfile", &files).unwrap().unwrap();
        assert_eq!(spec.source, ConfigKind::Dockerfile);
        assert_eq!(spec.build.dockerfile.as_deref(), Some("ci_cd/Dockerfile"));
        assert_eq!(spec.warnings[0].file, "ci_cd/Dockerfile");
        assert!(Dockerfile.load_at("missing/Dockerfile", &files).unwrap().is_none());
    }
}
