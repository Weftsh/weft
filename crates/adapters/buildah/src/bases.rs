//! The base images a Dockerfile's builds share. Each project's builds keep what they make in stores of their own
//! (`store`), and a base image is the same for every one of them: pulled once, into a store of its own that the builds
//! which name it read and none writes to, so a project's first build on `node:22`, or its first preview, pulls nothing
//! the server has.
//!
//! Only an image the Dockerfile names as one in a registry has one, by the registry's word for it: every other `FROM`
//! (an archive in the checkout, which says itself what it is called, another machine's platform, a name put together in
//! ways not read here) is the build's own to bring, in its own store. Read otherwise than buildah reads it, a
//! Dockerfile gets a store it has no use for, or none: no other project's either way.
//!
//! An image a `COPY` or a step's mount takes files from is brought in as one a stage starts from is: only a pull is told
//! who signs in to a registry (`registries`), so an image that is not every one's to have is had this way or not at all.

use std::collections::{BTreeMap, BTreeSet};
use std::env::consts::ARCH;

/// The registry images the Dockerfile `text` names, given the build arguments `args`: those its stages are built from,
/// and those they copy or mount files from.
pub(crate) fn bases(text: &str, args: &[(String, String)]) -> BTreeSet<String> {
    let mut read = Read { known: of_this_server(), ..Read::default() };
    super::args::instructions(text).iter().for_each(|instruction| read.instruction(instruction, args));
    read.images
}

/// What a Dockerfile may name with nothing said of it: the platform it is built on and for, which are one here.
fn of_this_server() -> BTreeMap<String, String> {
    let arch = match ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => other,
    };
    let facts =
        [("PLATFORM", format!("linux/{arch}")), ("OS", "linux".to_owned()), ("ARCH", arch.to_owned())];
    let both = |(what, value): (&str, String)| {
        [(format!("BUILD{what}"), value.clone()), (format!("TARGET{what}"), value)]
    };
    facts.into_iter().flat_map(both).collect()
}

/// A Dockerfile, as far as it is read.
#[derive(Default)]
struct Read {
    /// The arguments a `FROM` may name, with their values.
    known: BTreeMap<String, String>,
    in_a_stage: bool,
    /// What its stages are called.
    stages: Vec<String>,
    images: BTreeSet<String>,
}

impl Read {
    fn instruction(&mut self, instruction: &str, args: &[(String, String)]) {
        let mut words = instruction.split_whitespace();
        let word = words.next().unwrap_or_default().to_ascii_uppercase();
        let (flags, words): (Vec<&str>, Vec<&str>) = {
            let words: Vec<&str> = words.collect();
            let first = words.iter().position(|word| !word.starts_with("--")).unwrap_or(words.len());
            let (flags, rest) = words.split_at_checked(first).unwrap_or_default();
            (flags.to_vec(), rest.to_vec())
        };
        match (word.as_str(), words.as_slice()) {
            // The arguments a FROM may name are those before the first one.
            ("ARG", [declared, ..]) if !self.in_a_stage => {
                let (name, default) = declared
                    .split_once('=')
                    .map_or((*declared, None), |(name, default)| (name, Some(default)));
                let given = args.iter().find(|(key, _)| key == name).map(|(_, value)| value.clone());
                let default = || expanded(default?.trim_matches(['"', '\'']), &self.known);
                if let Some(value) = given.or_else(default) {
                    self.known.insert(name.to_owned(), value);
                }
            }
            ("FROM", [image, rest @ ..]) => {
                self.in_a_stage = true;
                let ours = self.known.get("BUILDPLATFORM").cloned();
                let platform = |flag: &&str| expanded(flag.strip_prefix("--platform=")?, &self.known);
                if flags.iter().all(|flag| platform(flag) == ours)
                    && let Some(image) = expanded(image, &self.known)
                {
                    self.image(&image);
                }
                if let [named, stage, ..] = rest
                    && named.eq_ignore_ascii_case("AS")
                {
                    self.stages.push(stage.to_ascii_lowercase());
                }
            }
            ("COPY", _) => {
                flags
                    .iter()
                    .filter_map(|flag| flag.strip_prefix("--from="))
                    .for_each(|from| self.image(from));
            }
            ("RUN", _) => {
                let mounts = flags.iter().filter_map(|flag| flag.strip_prefix("--mount="));
                let from =
                    mounts.flat_map(|mount| mount.split(',')).filter_map(|word| word.strip_prefix("from="));
                from.for_each(|from| self.image(from));
            }
            _ => {}
        }
    }

    /// Takes `image` for one in a registry unless it can be anything else: a stage by its name or its number, too.
    fn image(&mut self, image: &str) {
        if in_a_registry(image)
            && image != "scratch"
            && image.parse::<u32>().is_err()
            && !self.stages.contains(&image.to_ascii_lowercase())
        {
            self.images.insert(image.to_owned());
        }
    }
}

/// `text` with `$NAME`, `${NAME}` and `${NAME:-default}` replaced by what is known of them; none where it asks for more
/// than that, or for a name that is not known.
fn expanded(text: &str, known: &BTreeMap<String, String>) -> Option<String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('$') {
        out.push_str(before);
        let (name, left) = match after.strip_prefix('{') {
            Some(braced) => braced.split_once('}')?,
            None => {
                let end =
                    after.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(after.len());
                after.split_at_checked(end)?
            }
        };
        let (name, default) = name.split_once(":-").map_or((name, None), |(name, or)| (name, Some(or)));
        out.push_str(known.get(name).map(String::as_str).filter(|value| !value.is_empty()).or(default)?);
        rest = left;
    }
    out.push_str(rest);
    Some(out)
}

/// What buildah takes before a `:` for a place to read an image from, and not for the image's name.
const TRANSPORTS: [&str; 11] = [
    "atomic",
    "containers-storage",
    "dir",
    "docker",
    "docker-archive",
    "docker-daemon",
    "oci",
    "oci-archive",
    "ostree",
    "sif",
    "tarball",
];

/// The longest name an image is given a store by: a file's may be 255.
const LONGEST: usize = 200;

/// Whether `image` can only be an image's name in a registry: `node:22`, `ghcr.io/acme/base@sha256:...`,
/// `registry.example:5000/base`; not `oci:/a/path` or `docker-archive:base.tar`, which buildah reads from its disk,
/// nor what only this server has (`localhost/...`).
fn in_a_registry(image: &str) -> bool {
    let (name, digest) = image.split_once('@').unwrap_or((image, "sha256:0"));
    let plain = |text: &str| {
        text.starts_with(|c: char| c.is_ascii_alphanumeric())
            && text.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    };
    let from_a_transport = name.split_once(':').is_some_and(|(before, _)| TRANSPORTS.contains(&before));
    let (path, last) = name.rsplit_once('/').unwrap_or(("docker.io", name));
    let (last, tag) = last.split_once(':').unwrap_or((last, "latest"));
    let mut parts = path.split('/');
    let host = parts.next().unwrap_or_default();
    let (host, port) = host.split_once(':').unwrap_or((host, "443"));
    image.len() <= LONGEST
        && plain(host)
        && host != "localhost"
        && !from_a_transport
        && port.parse::<u16>().is_ok()
        && parts.all(plain)
        && plain(last)
        && plain(tag)
        && digest.split_once(':').is_some_and(|(kind, sum)| plain(kind) && plain(sum))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(text: &str, args: &[(&str, &str)]) -> Vec<String> {
        let args: Vec<(String, String)> =
            args.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
        bases(text, &args).into_iter().collect()
    }

    #[test]
    fn leaves_a_name_too_long_for_a_file_to_the_build() {
        let named = |length: usize| format!("ghcr.io/{}", "a".repeat(length - 8));
        assert_eq!(
            of(&format!("FROM {}\nFROM {}", named(LONGEST), named(LONGEST + 1)), &[]),
            [named(LONGEST)]
        );
    }

    #[test]
    fn finds_every_stages_base_and_no_stage_or_scratch() {
        let text = "ARG NODE=22\nARG OS\nFROM node:${NODE}-slim AS Build\nARG NODE=20\nRUN npm ci\n\
                    FROM build AS test\nFROM $OS\nFROM scratch\nfrom ghcr.io/acme/base@sha256:ab12 as last\n";
        assert_eq!(
            of(text, &[("OS", "debian:13")]),
            ["debian:13", "ghcr.io/acme/base@sha256:ab12", "node:22-slim"]
        );
        assert_eq!(of("ARG V=\"3.20\"\nFROM alpine:$V", &[("V", "3.21")]), ["alpine:3.21"]);
        assert_eq!(of("FROM registry.example:5000/a/b", &[]), ["registry.example:5000/a/b"]);
    }

    /// Whatever else buildah takes after FROM is left to the build: an archive in the checkout, which could call
    /// itself `node:22` in the store every project's builds read, another store by its path, a platform of its own.
    #[test]
    fn leaves_what_is_no_registrys_image_to_the_build() {
        for from in [
            "oci:/var/lib/weft/x",
            "docker-archive:./node.tar",
            "oci-archive:base/node.tar:docker.io/library/node:22",
            "containers-storage:[overlay@/var/lib/weft/a+/run/a]localhost/weft-prj_a",
            "docker://node:22",
            "dir:base",
            "docker-archive:node.tar",
            "localhost/base",
            "--platform=linux/s390x node:22",
            "--platform=$OTHER node:22",
            "${BASE:+node:22}",
            "$MISSING",
            "../node",
            "/etc",
            "",
        ] {
            assert_eq!(of(&format!("FROM {from}\n"), &[]), Vec::<String>::new(), "{from}");
        }
    }

    /// Only a pull signs in to a registry, so an image that takes a sign-in is found however it is honestly written.
    #[test]
    fn finds_an_image_by_its_platform_its_default_and_what_is_only_copied_or_mounted_from_it() {
        let own = "FROM --platform=$BUILDPLATFORM ghcr.io/acme/a AS build\nFROM --platform=linux/s390x x.example/b as b\n\
                   FROM build\nCOPY --chown=1:1 --from=build /a /\nCOPY --from=0 /a /\nCOPY --from=B /a /\nCOPY a /\n";
        assert_eq!(of(own, &[]), ["ghcr.io/acme/a"], "and no stage, by its name or its number");
        let composed = "ARG TAG=1\nARG BASE=ghcr.io/acme/a:$TAG\nARG OTHER\nARG TARGETARCH\nFROM $BASE\n\
                        FROM ${OTHER:-x.example/b}\nFROM x.example/c:$TARGETARCH-$BUILDOS\n";
        let arch = of_this_server().remove("TARGETARCH").unwrap();
        let last = format!("x.example/c:{arch}-linux");
        assert_eq!(of(composed, &[]), ["ghcr.io/acme/a:1", "x.example/b", &last]);
        let copied = "FROM scratch\nCOPY --link --from=ghcr.io/astral-sh/uv:0.9 /uv /\nCOPY --from=$OTHER /a /\n\
                      RUN --mount=type=cache,target=/c --mount=from=x.example/b,type=bind,target=/b --from=no echo\n";
        assert_eq!(of(copied, &[]), ["ghcr.io/astral-sh/uv:0.9", "x.example/b"]);
    }
}
