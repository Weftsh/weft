//! The base images a Dockerfile's builds share. Each project's builds keep what they make in stores of their own
//! (`store`), and a base image is the same for every one of them: pulled once, into a store of its own that the builds
//! which name it read and none writes to, so a project's first build on `node:22`, or its first preview, pulls nothing
//! the server has.
//!
//! Only a base the Dockerfile names as an image in a registry has one, by the registry's word for it: every other
//! `FROM` (an archive in the checkout, which says itself what it is called, a platform of its own, a name put together
//! in ways not read here) is the build's own to bring, in its own store. Read otherwise than buildah reads it, a
//! Dockerfile gets a store it has no use for, or none: no other project's either way.

use std::collections::{BTreeMap, BTreeSet};

/// The registry images the stages of the Dockerfile `text` are built from, given the build arguments `args`.
pub(crate) fn bases(text: &str, args: &[(String, String)]) -> BTreeSet<String> {
    let mut known: BTreeMap<String, String> = BTreeMap::new();
    let mut stages: Vec<String> = Vec::new();
    let mut bases = BTreeSet::new();
    let mut in_a_stage = false;
    for instruction in super::args::instructions(text) {
        let mut words = instruction.split_whitespace();
        let word = words.next().unwrap_or_default().to_ascii_uppercase();
        let words: Vec<&str> = words.collect();
        match (word.as_str(), words.as_slice()) {
            // The arguments a FROM may name are those before the first one.
            ("ARG", [declared, ..]) if !in_a_stage => {
                let (name, default) = declared.split_once('=').unwrap_or((declared, ""));
                let given = args.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str());
                known.insert(name.to_owned(), given.unwrap_or(default).trim_matches(['"', '\'']).to_owned());
            }
            ("FROM", [image, rest @ ..]) => {
                in_a_stage = true;
                let image = expanded(image, &known).filter(|image| {
                    in_a_registry(image)
                        && image != "scratch"
                        && !stages.contains(&image.to_ascii_lowercase())
                });
                bases.extend(image);
                if let [named, stage, ..] = rest
                    && named.eq_ignore_ascii_case("AS")
                {
                    stages.push(stage.to_ascii_lowercase());
                }
            }
            _ => {}
        }
    }
    bases
}

/// `text` with `$NAME` and `${NAME}` replaced by what is known of them; none where it asks for more than that
/// (`${NAME:-default}`, a name that is not known).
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
        out.push_str(known.get(name)?);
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
            "--platform=linux/arm64 node:22",
            "${BASE:-node:22}",
            "$MISSING",
            "../node",
            "/etc",
            "",
        ] {
            assert_eq!(of(&format!("FROM {from}\n"), &[]), Vec::<String>::new(), "{from}");
        }
    }
}
