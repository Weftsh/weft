//! A preview's front page as Chrome draws it (decision 0084). Headless Chrome comes from a pinned image, built once
//! on this server by the image builder a Dockerfile app uses (decision 0077), and runs as a build command does
//! (decision 0062): in a container as `nobody`, on the server's network, with a throwaway copy of the image's
//! filesystem as its whole root (none of the server's programs, folders or settings), as `weft run` runs against an
//! image (decision 0083). It opens the page through the router beside the agent, its name pointed there, with a grant
//! that takes it past the preview's sign-in; the picture is kept where the router serves it.

use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use weft_adapter_crypto::HmacSha256;
use weft_application::redact_cut;
use weft_contracts::{
    SMOKE_GRANT_PARAM, SMOKE_GRANT_PURPOSE, SMOKE_GRANT_SECONDS, screenshot_file, smoke_grant,
};
use weft_domain::{ImageConfig, RevisionId, ScreenshotToken, Timestamp};
use weft_folders::Folder;
use weft_ports::{CommandRunner, CommandSpec, ImageBuilder, MessageAuth};

use crate::pinned::Pinned;

/// The image Chrome comes from unless `WEFT_SCREENSHOT_IMAGE` names another: chromedp's headless shell, pinned by its
/// digest (an index of amd64 and arm64 images).
pub(crate) const DEFAULT_IMAGE: &str = "docker.io/chromedp/headless-shell:159.0.8154.13@sha256:\
     381353d3530ab9d579d2fe8b9c0f4519c995617f5a71daf6bb649e2d12005bd9";

/// Chrome in chromedp's image, which draws only when asked over DevTools (`DRAW`); another image's entrypoint is taken
/// to be a Chrome that knows `--screenshot`.
const HEADLESS_SHELL: &str = "headless-shell/headless-shell";
/// Asks chromedp's Chrome for the picture, inside its container.
const DRAW: &str = include_str!("screenshot.sh");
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
    /// `key`; keeps the picture where the router serves it, and says its name, or why there is none. `now` is asked once
    /// Chrome's image is there: a server's first takes minutes to fetch, and a grant is good for two.
    pub(crate) fn take(
        &self,
        host: &str,
        revision: &RevisionId,
        key: &str,
        now: impl FnOnce() -> Timestamp,
    ) -> Result<ScreenshotToken, String> {
        let name = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-';
        if host.is_empty() || !host.chars().all(name) {
            return Err(format!("no screenshot: `{host}` is not a name Chrome is handed"));
        }
        let (router, port) = address(self.router)?;
        let (rootfs, image) = self.chrome()?;
        let shot = format!("/{SHOT}");
        let (program, asked) = if rootfs.join(HEADLESS_SHELL).is_file() {
            let draw = ["/bin/bash", "-c", DRAW, "chrome", &shot, &format!("/{HEADLESS_SHELL}")];
            (draw.map(str::to_owned).to_vec(), vec!["--remote-debugging-pipe".to_owned()])
        } else if !image.entrypoint.is_empty() {
            (image.entrypoint, vec!["--timeout=10000".to_owned(), format!("--screenshot={shot}")])
        } else {
            return Err(format!("no screenshot: {} names no Chrome to run", self.image));
        };
        let until = now().as_millis() / 1_000 + SMOKE_GRANT_SECONDS;
        let grant = smoke_grant(host, until, |message| {
            HmacSha256::derived_from(key, SMOKE_GRANT_PURPOSE).sign(message)
        });
        let shown = if port == 80 { String::new() } else { format!(":{port}") };
        let url = format!("http://{host}{shown}/?{SMOKE_GRANT_PARAM}={grant}");
        let flags = [
            "--headless",
            "--no-sandbox",
            "--disable-gpu",
            "--disable-dev-shm-usage",
            "--hide-scrollbars",
            "--no-first-run",
            "--user-data-dir=/tmp/chrome",
            "--window-size=1280,800",
        ];
        let resolved = format!("--host-resolver-rules=MAP {host} {router}");
        let words = program.into_iter().chain(flags.map(str::to_owned)).chain(asked).chain([resolved, url]);
        let line = format!("exec {}", words.map(|word| quote(&word)).collect::<Vec<_>>().join(" "));
        self.shoot(&rootfs, &line, revision, port).map_err(|why| without(&why, &grant))
    }

    /// Runs `line` in a throwaway copy of Chrome's filesystem, reaching the router's `port` on the server's loopback
    /// and nothing else there, and keeps the picture it leaves. Why there is none may quote the grant in `line`: `take`,
    /// the one that asks, takes it out.
    fn shoot(
        &self,
        rootfs: &Path,
        line: &str,
        revision: &RevisionId,
        port: u16,
    ) -> Result<ScreenshotToken, String> {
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
            reach: &[port],
            services: None,
        };
        let ran = self.runner.run(&spec);
        let kept = picture(&copy).and_then(|png| self.keep(revision, &png));
        let _ = weft_folders::remove(&run);
        let last = |tail: &str| {
            tail.lines()
                .rev()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .map(|line| format!("said `{line}`"))
        };
        match (kept, ran) {
            (Ok(token), _) => Ok(token),
            (Err(_), Ok(outcome)) if outcome.timed_out => {
                let said =
                    last(&outcome.output_tail).map_or(String::new(), |said| format!(", and last {said}"));
                Err(format!("no screenshot: Chrome took longer than {} s{said}", SHOT_LIMIT.as_secs()))
            }
            (Err(why), Ok(outcome)) => {
                Err(last(&outcome.output_tail).map_or(why, |said| format!("no screenshot: Chrome {said}")))
            }
            (Err(_), Err(error)) => Err(format!("no screenshot: Chrome did not start: {}", error.reason)),
        }
    }

    /// Chrome's filesystem and how its image runs, built the first time it is needed.
    fn chrome(&self) -> Result<(PathBuf, ImageConfig), String> {
        let pinned = Pinned {
            what: "Chrome's image",
            image: self.image,
            under: &self.data_dir.join("smoke-chrome"),
            tag: "localhost/weft-smoke-chrome",
            limit: BUILD_LIMIT,
        };
        let (rootfs, image, _) = pinned.had(self.images).map_err(|e| format!("no screenshot: {e}"))?;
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

/// The picture Chrome left in its `root`: a PNG of `LARGEST` bytes at most, in a file of its own. A link is refused,
/// not followed: whatever ran in the container could have left one to a file of the server's, which would be served.
fn picture(root: &Path) -> Result<Vec<u8>, String> {
    let bytes =
        Folder::open(root).and_then(|root| root.read(SHOT, LARGEST)).map_err(|error| match error.kind() {
            ErrorKind::NotFound => "no screenshot: Chrome drew nothing".to_owned(),
            _ => "no screenshot: what Chrome left is not a picture".to_owned(),
        })?;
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

/// `why` there is no picture without the `grant` Chrome was handed, which it may have printed whole, cut short, or as
/// its tag alone: that Chrome and the router are all that know it (decision 0084).
fn without(why: &str, grant: &str) -> String {
    let tag = grant.split_once('.').map_or(grant, |(_, tag)| tag);
    redact_cut(&redact_cut(why, grant), tag)
}

/// `word` as one word to `sh`.
fn quote(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
}

#[cfg(test)]
#[path = "screenshot_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "screenshot_grant_tests.rs"]
mod grant_tests;
