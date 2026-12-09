//! A preview's front page as Chrome draws it (decision 0084). Headless Chrome comes from a pinned image, built once
//! on this server by the image builder a Dockerfile app uses (decision 0077), and runs as a build command does
//! (decision 0062): in a container as `nobody`, on the server's network, with a throwaway copy of the image's
//! filesystem as its whole root (none of the server's programs, folders or settings), as `weft run` runs against an
//! image (decision 0083). It opens the page through the router beside the agent, its name pointed there, with a grant
//! that takes it past the preview's sign-in; the picture is kept where the router serves it.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use weft_adapter_crypto::HmacSha256;
use weft_contracts::{
    SMOKE_GRANT_PARAM, SMOKE_GRANT_PURPOSE, SMOKE_GRANT_SECONDS, screenshot_file, smoke_grant,
};
use weft_domain::{ImageConfig, RevisionId, ScreenshotToken, Timestamp};
use weft_ports::{CommandRunner, CommandSpec, ImageBuild, ImageBuilder, MessageAuth};

/// The image Chrome comes from unless `WEFT_SCREENSHOT_IMAGE` names another: chromedp's headless shell, pinned by its
/// digest (an index of amd64 and arm64 images).
pub(crate) const DEFAULT_IMAGE: &str = "docker.io/chromedp/headless-shell:159.0.8154.13@sha256:\
     381353d3530ab9d579d2fe8b9c0f4519c995617f5a71daf6bb649e2d12005bd9";

/// Chrome in chromedp's image; another image's entrypoint is taken to be Chrome.
const HEADLESS_SHELL: &str = "headless-shell/headless-shell";
/// Where Chrome writes the picture: at the root of its copy, which outlives the container, unlike its `/tmp`.
const SHOT: &str = "weft-shot.png";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
/// The most of a picture kept: a 1280×800 page is a few hundred kilobytes.
const LARGEST: u64 = 8 * 1024 * 1024;
/// How long the image may take to build (the first time, a pull of about 100 MB), and a shot to be taken.
const BUILD_LIMIT: Duration = Duration::from_secs(600);
const SHOT_LIMIT: Duration = Duration::from_secs(60);

/// What takes a preview's screenshot on this server.
pub(crate) struct Camera<'a> {
    pub(crate) data_dir: &'a Path,
    /// The image Chrome comes from.
    pub(crate) image: &'a str,
    /// The router beside the agent: `http://127.0.0.1:8080`.
    pub(crate) router: &'a str,
    pub(crate) images: Option<&'a dyn ImageBuilder>,
    pub(crate) runner: &'a dyn CommandRunner,
}

impl Camera<'_> {
    /// Takes `host`'s front page, a deployment of `revision`, past its sign-in with a grant made with the server's own
    /// `key` at `now`; keeps the picture where the router serves it, and says its name, or why there is none.
    pub(crate) fn take(
        &self,
        host: &str,
        revision: &RevisionId,
        key: &str,
        now: Timestamp,
    ) -> Result<ScreenshotToken, String> {
        let name = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-';
        if host.is_empty() || !host.chars().all(name) {
            return Err(format!("no screenshot: `{host}` is not a name Chrome is handed"));
        }
        let (router, port) = address(self.router)?;
        let (rootfs, image) = self.chrome()?;
        let program = if rootfs.join(HEADLESS_SHELL).is_file() {
            vec![format!("/{HEADLESS_SHELL}")]
        } else if !image.entrypoint.is_empty() {
            image.entrypoint
        } else {
            return Err(format!("no screenshot: {} names no Chrome to run", self.image));
        };
        let until = now.as_millis() / 1_000 + SMOKE_GRANT_SECONDS;
        let grant = smoke_grant(host, until, |message| {
            HmacSha256::derived_from(key, SMOKE_GRANT_PURPOSE).sign(message)
        });
        let port = if port == 80 { String::new() } else { format!(":{port}") };
        let url = format!("http://{host}{port}/?{SMOKE_GRANT_PARAM}={grant}");
        let flags = [
            "--headless",
            "--no-sandbox",
            "--disable-gpu",
            "--disable-dev-shm-usage",
            "--hide-scrollbars",
            "--no-first-run",
            "--user-data-dir=/tmp/chrome",
            "--window-size=1280,800",
            "--timeout=10000",
        ];
        let words = program.iter().map(String::as_str).chain(flags).map(str::to_owned).chain([
            format!("--host-resolver-rules=MAP {host} {router}"),
            format!("--screenshot=/{SHOT}"),
            url,
        ]);
        let line = format!("exec {}", words.map(|word| quote(&word)).collect::<Vec<_>>().join(" "));
        self.shoot(&rootfs, &line, revision)
    }

    /// Runs `line` in a throwaway copy of Chrome's filesystem, and keeps the picture it leaves.
    fn shoot(&self, rootfs: &Path, line: &str, revision: &RevisionId) -> Result<ScreenshotToken, String> {
        let run = self.data_dir.join("smoke-chrome").join("run");
        let copy = run.join("rootfs");
        crate::one_off::copy_build(rootfs, &copy).map_err(|why| format!("no screenshot: {why}"))?;
        let env = [("PATH".to_owned(), ImageConfig::PATH.to_owned())];
        let spec = CommandSpec {
            command: line,
            dir: &copy,
            checkout: &run,
            env: &env,
            timeout: SHOT_LIMIT,
            output: None,
            wrapper: None,
            home: None,
            image_root: Some(&copy),
            system_root: None,
            toolchain: &[],
            programs: &[],
        };
        let ran = self.runner.run(&spec);
        let kept = picture(&copy.join(SHOT)).and_then(|png| self.keep(revision, &png));
        let _ = std::fs::remove_dir_all(&run);
        match (kept, ran) {
            (Ok(token), _) => Ok(token),
            (Err(_), Ok(outcome)) if outcome.timed_out => {
                Err(format!("no screenshot: Chrome took longer than {} s", SHOT_LIMIT.as_secs()))
            }
            (Err(why), Ok(outcome)) => {
                let last = outcome.output_tail.lines().rev().find(|line| !line.trim().is_empty());
                Err(last.map_or(why, |last| format!("no screenshot: Chrome said `{}`", last.trim())))
            }
            (Err(_), Err(error)) => Err(format!("no screenshot: Chrome did not start: {}", error.reason)),
        }
    }

    /// Chrome's filesystem and how its image runs, built the first time it is needed.
    fn chrome(&self) -> Result<(PathBuf, ImageConfig), String> {
        let digest = weft_adapter_crypto::sha256_hex(self.image.as_bytes());
        let dir = self.data_dir.join("smoke-chrome").join(digest.get(..16).unwrap_or(&digest));
        let (rootfs, made) = (dir.join("rootfs"), dir.join("image.json"));
        if let Some(image) = std::fs::read(&made).ok().and_then(|json| serde_json::from_slice(&json).ok()) {
            return Ok((rootfs, image));
        }
        let Some(images) = self.images else {
            return Err(
                "no screenshot: Chrome's image is built with buildah, which this server lacks".to_owned()
            );
        };
        let _ = std::fs::remove_dir_all(&dir);
        let prepared = std::fs::create_dir_all(dir.join("context"))
            .and_then(|()| std::fs::create_dir_all(&rootfs))
            .and_then(|()| std::fs::write(dir.join("context/Dockerfile"), format!("FROM {}\n", self.image)));
        prepared.map_err(|e| format!("no screenshot: cannot prepare Chrome's image: {e}"))?;
        let build = ImageBuild {
            context: &dir.join("context"),
            dockerfile: "Dockerfile",
            tag: "localhost/weft-smoke-chrome",
            args: &[],
            rootfs: &rootfs,
            timeout: BUILD_LIMIT,
            output: Some(&dir.join("build.log")),
        };
        let image = images.build(&build).map_err(|e| format!("no screenshot: Chrome's image: {e}"))?;
        let json = serde_json::to_vec(&image).map_err(|e| e.to_string())?;
        std::fs::write(&made, json).map_err(|e| format!("no screenshot: cannot keep Chrome's image: {e}"))?;
        Ok((rootfs, image))
    }

    /// Keeps `png` where the router serves it for `revision`, under a name nobody can guess.
    fn keep(&self, revision: &RevisionId, png: &[u8]) -> Result<ScreenshotToken, String> {
        let mut random = [0u8; 16];
        let read = std::fs::File::open("/dev/urandom").and_then(|mut file| file.read_exact(&mut random));
        read.map_err(|e| format!("no screenshot: cannot name it: {e}"))?;
        let hex: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
        let token = ScreenshotToken::parse(&hex).map_err(|e| e.to_string())?;
        let path = self.data_dir.join(screenshot_file(revision, &token));
        let temp = path.with_extension("png.tmp");
        let written = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| {
            let mut file = std::fs::File::create(&temp)?;
            file.write_all(png)?;
            file.sync_all()?;
            std::fs::rename(&temp, &path)
        });
        written.map_err(|e| format!("no screenshot: cannot keep it: {e}"))?;
        Ok(token)
    }
}

/// The picture Chrome left at `path`: a PNG of `LARGEST` bytes at most, in a file of its own. A link is refused, not
/// followed: whatever ran in the container could have left one to a file of the server's, which would be served.
fn picture(path: &Path) -> Result<Vec<u8>, String> {
    let meta =
        std::fs::symlink_metadata(path).map_err(|_| "no screenshot: Chrome drew nothing".to_owned())?;
    if !meta.file_type().is_file() || meta.len() > LARGEST {
        return Err("no screenshot: what Chrome left is not a picture".to_owned());
    }
    let bytes = std::fs::read(path).map_err(|e| format!("no screenshot: {e}"))?;
    if bytes.starts_with(PNG) {
        Ok(bytes)
    } else {
        Err("no screenshot: what Chrome left is not a PNG".to_owned())
    }
}

/// The router's address and port, from `http://<address>:<port>`: Chrome is pointed there by name.
fn address(router: &str) -> Result<(String, u16), String> {
    let rest = router.trim_end_matches('/').strip_prefix("http://");
    let parsed = rest.and_then(|rest| match rest.rsplit_once(':') {
        Some((address, port)) => Some((address.to_owned(), port.parse().ok()?)),
        None => Some((rest.to_owned(), 80)),
    });
    parsed
        .filter(|(address, _)| !address.is_empty() && !address.contains('/'))
        .ok_or_else(|| format!("no screenshot: the router is not at a plain HTTP address ({router})"))
}

/// `word` as one word to `sh`.
fn quote(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
}

#[cfg(test)]
#[path = "screenshot_tests.rs"]
mod tests;
