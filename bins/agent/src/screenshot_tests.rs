use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use weft_contracts::smoke_grant_holds;
use weft_ports::{CommandError, CommandOutcome, ImageBuild, ImageBuildError};
use weft_testkit::TempDir;

use super::*;

const KEY: &str = "4f1c0ffee4f1c0ffee4f1c0ffee4f1c0ffee4f1c0ffee4f1c0ffee4f1c0ffee12";
const HOST: &str = "x--shop.preview.test";
const NOW_MS: u64 = 1_000_000_000;
const PICTURE: &[u8] = b"\x89PNG\r\n\x1a\n the front page";

/// Builds an image whose filesystem holds `files`, and how it runs; counts its builds.
struct Images {
    files: &'static [&'static str],
    image: ImageConfig,
    built: AtomicUsize,
}

impl Images {
    fn chromedp() -> Self {
        Self { files: &[HEADLESS_SHELL], image: ImageConfig::default(), built: AtomicUsize::new(0) }
    }
}

impl ImageBuilder for Images {
    fn build(&self, build: &ImageBuild<'_>) -> Result<ImageConfig, ImageBuildError> {
        self.built.fetch_add(1, Ordering::SeqCst);
        let dockerfile = std::fs::read_to_string(build.context.join(build.dockerfile)).unwrap();
        assert_eq!(dockerfile, "FROM chrome:1\n");
        for file in self.files {
            let path = build.rootfs.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "chrome").unwrap();
        }
        Ok(self.image.clone())
    }
}

/// What a run was handed, and where its copy of Chrome's filesystem was.
#[derive(Debug, Clone)]
struct Ran {
    command: String,
    dir: PathBuf,
    checkout: PathBuf,
    image_root: Option<PathBuf>,
    env: Vec<(String, String)>,
    timeout: Duration,
    reach: Vec<u16>,
}

/// Plays Chrome: `draw` leaves what it likes in the copy's root, then the run ends with `outcome`.
struct Chrome {
    draw: fn(&Path),
    outcome: CommandOutcome,
    ran: Mutex<Vec<Ran>>,
}

impl Chrome {
    fn drawing(draw: fn(&Path)) -> Self {
        let outcome = CommandOutcome {
            succeeded: true,
            exit_code: Some(0),
            timed_out: false,
            output_tail: String::new(),
        };
        Self { draw, outcome, ran: Mutex::default() }
    }

    fn last(&self) -> Ran {
        self.ran.lock().unwrap().last().cloned().unwrap()
    }
}

impl CommandRunner for Chrome {
    fn run(&self, spec: &CommandSpec<'_>) -> Result<CommandOutcome, CommandError> {
        self.ran.lock().unwrap().push(Ran {
            command: spec.command.to_owned(),
            dir: spec.dir.to_path_buf(),
            checkout: spec.checkout.to_path_buf(),
            image_root: spec.image_root.map(Path::to_path_buf),
            env: spec.env.to_vec(),
            timeout: spec.timeout,
            reach: spec.reach.to_vec(),
        });
        (self.draw)(spec.image_root.unwrap());
        Ok(self.outcome.clone())
    }
}

fn draws_the_page(root: &Path) {
    std::fs::write(root.join(SHOT), PICTURE).unwrap();
}

fn take(
    data: &TempDir,
    images: Option<&dyn ImageBuilder>,
    chrome: &Chrome,
) -> Result<ScreenshotToken, String> {
    take_from(data, images, chrome, "http://127.0.0.1:8080", HOST)
}

fn take_from(
    data: &TempDir,
    images: Option<&dyn ImageBuilder>,
    chrome: &Chrome,
    router: &str,
    host: &str,
) -> Result<ScreenshotToken, String> {
    let camera = Camera { data_dir: data.path(), image: "chrome:1", router, images, runner: chrome };
    camera.take(host, &RevisionId::parse("rev_1").unwrap(), KEY, || Timestamp::from_millis(NOW_MS))
}

/// Whether the grant in the address Chrome was sent to is good at a second of the clock.
fn grant_holds(ran: &Ran, at: u64) -> bool {
    let (_, grant) = ran.command.trim_end_matches('\'').rsplit_once("weft-smoke=").unwrap();
    smoke_grant_holds(grant, HOST, at, |message, tag| {
        HmacSha256::derived_from(KEY, SMOKE_GRANT_PURPOSE).verify(message, tag)
    })
}

#[test]
fn draws_the_front_page_in_chrome_from_its_own_image_past_sign_in() {
    let data = TempDir::new("agent-screenshot");
    let (images, chrome) = (Images::chromedp(), Chrome::drawing(draws_the_page));
    let token = take(&data, Some(&images), &chrome).unwrap();
    let kept = data.path().join(format!("screenshots/rev_1/{}.png", token.as_str()));
    assert_eq!(std::fs::read(kept).unwrap(), PICTURE, "where the router serves it");
    let ran = chrome.last();
    assert!(!data.path().join("smoke-chrome/run").exists());
    // Its whole root is a copy of the image's filesystem, inside the folder the container sees, gone afterwards.
    assert_eq!(ran.image_root.as_deref(), Some(ran.dir.as_path()));
    assert_eq!(ran.image_root, Some(ran.checkout.join("rootfs")));
    assert!(!ran.checkout.exists(), "the copy is removed");
    assert_eq!(ran.env, [("PATH".to_owned(), ImageConfig::PATH.to_owned())], "nothing of the agent's own");
    assert_eq!(ran.timeout, SHOT_LIMIT);
    assert_eq!(ran.reach, [8080], "the router's port on the server's loopback, and nothing else there");
    assert!(ran.command.starts_with("exec '/headless-shell/headless-shell' '--headless' '--no-sandbox'"));
    for word in [
        "'--window-size=1280,800'",
        "'--timeout=10000'",
        "'--host-resolver-rules=MAP x--shop.preview.test 127.0.0.1'",
        "'--screenshot=/weft-shot.png'",
    ] {
        assert!(ran.command.contains(word), "{word} in {}", ran.command);
    }
    // The page, by its own name on the router's port, with a grant for that name alone, for two minutes.
    let url = ran.command.rsplit(' ').next().unwrap().trim_matches('\'');
    let grant = url.strip_prefix("http://x--shop.preview.test:8080/?weft-smoke=").unwrap();
    let verify =
        |message: &[u8], tag: &[u8]| HmacSha256::derived_from(KEY, SMOKE_GRANT_PURPOSE).verify(message, tag);
    let now = NOW_MS / 1_000;
    assert!(smoke_grant_holds(grant, HOST, now, verify));
    assert!(smoke_grant_holds(grant, HOST, now + 120, verify));
    assert!(!smoke_grant_holds(grant, HOST, now + 121, verify), "until two minutes on");
    assert!(!smoke_grant_holds(grant, "y--shop.preview.test", now, verify));
    // The image is built once; each shot after takes a fresh copy of it.
    let second = take(&data, Some(&images), &chrome).unwrap();
    assert_ne!(second, token, "a new name each time");
    assert_eq!(images.built.load(Ordering::SeqCst), 1);
}

#[test]
fn a_grant_is_good_from_when_chrome_starts_however_long_its_image_took_to_fetch() {
    /// An image that takes five minutes of the clock to fetch, as the first one on a server may.
    struct Slow<'a>(Images, &'a AtomicU64);
    impl ImageBuilder for Slow<'_> {
        fn build(&self, build: &ImageBuild<'_>) -> Result<ImageConfig, ImageBuildError> {
            self.1.fetch_add(300_000, Ordering::SeqCst);
            self.0.build(build)
        }
    }
    let (data, clock) = (TempDir::new("agent-screenshot-slow"), AtomicU64::new(NOW_MS));
    let (images, chrome) = (Slow(Images::chromedp(), &clock), Chrome::drawing(draws_the_page));
    let camera = Camera {
        data_dir: data.path(),
        image: "chrome:1",
        router: "http://127.0.0.1:8080",
        images: Some(&images),
        runner: &chrome,
    };
    let now = || Timestamp::from_millis(clock.load(Ordering::SeqCst));
    camera.take(HOST, &RevisionId::parse("rev_1").unwrap(), KEY, now).unwrap();
    let (ran, starts) = (chrome.last(), NOW_MS / 1_000 + 300);
    assert!(grant_holds(&ran, starts), "as Chrome starts");
    assert!(grant_holds(&ran, starts + SHOT_LIMIT.as_secs()), "for as long as Chrome is given");
    assert!(!grant_holds(&ran, starts + 121), "and no longer than any grant");
}

#[test]
fn runs_another_images_entrypoint_as_chrome_and_says_when_there_is_none() {
    let data = TempDir::new("agent-screenshot-other");
    let image = ImageConfig { entrypoint: vec!["chromium-browser".to_owned()], ..ImageConfig::default() };
    let images = Images { files: &[], image, built: AtomicUsize::new(0) };
    let chrome = Chrome::drawing(draws_the_page);
    let on_80 = take_from(&data, Some(&images), &chrome, "http://127.0.0.1", HOST);
    assert!(on_80.is_ok(), "{on_80:?}");
    let Ran { command, reach, .. } = chrome.last();
    assert_eq!(reach, [80]);
    assert!(command.starts_with("exec 'chromium-browser' '--headless'"), "{command}");
    assert!(command.contains("'http://x--shop.preview.test/?weft-smoke="), "no port on 80: {command}");
    let other = TempDir::new("agent-screenshot-none");
    let images = Images { files: &[], image: ImageConfig::default(), built: AtomicUsize::new(0) };
    let none = take(&other, Some(&images), &Chrome::drawing(draws_the_page)).unwrap_err();
    assert_eq!(none, "no screenshot: chrome:1 names no Chrome to run");
}

#[test]
fn keeps_no_link_chrome_leaves_in_place_of_a_picture() {
    let data = TempDir::new("agent-screenshot-link");
    let secret = data.path().join("local-key");
    std::fs::write(&secret, [PICTURE, b"the server's own key"].concat()).unwrap();
    let chrome = Chrome::drawing(|root| {
        let secret = root.ancestors().nth(3).unwrap().join("local-key");
        std::os::unix::fs::symlink(secret, root.join(SHOT)).unwrap();
    });
    let refused = take(&data, Some(&Images::chromedp()), &chrome).unwrap_err();
    assert_eq!(refused, "no screenshot: what Chrome left is not a picture");
    assert!(!data.path().join("screenshots/rev_1").exists(), "nothing kept");
}

#[test]
fn says_why_there_is_no_screenshot() {
    let data = TempDir::new("agent-screenshot-why");
    let images = Images::chromedp();
    let without = take(&data, None, &Chrome::drawing(draws_the_page)).unwrap_err();
    assert!(without.contains("buildah"), "{without}");
    let mut quiet = Chrome::drawing(|_| {});
    quiet.outcome.output_tail = "[1205:1205:ERROR] cannot open display\n\n".to_owned();
    let said = take(&data, Some(&images), &quiet).unwrap_err();
    assert_eq!(said, "no screenshot: Chrome said `[1205:1205:ERROR] cannot open display`");
    quiet.outcome.timed_out = true;
    assert_eq!(
        take(&data, Some(&images), &quiet).unwrap_err(),
        "no screenshot: Chrome took longer than 60 s, and last said `[1205:1205:ERROR] cannot open display`"
    );
    quiet.outcome.output_tail = "\n".to_owned();
    assert_eq!(
        take(&data, Some(&images), &quiet).unwrap_err(),
        "no screenshot: Chrome took longer than 60 s"
    );
    let not_png = Chrome::drawing(|root| std::fs::write(root.join(SHOT), "<html>").unwrap());
    assert_eq!(
        take(&data, Some(&images), &not_png).unwrap_err(),
        "no screenshot: what Chrome left is not a PNG"
    );
    let drawn = Chrome::drawing(draws_the_page);
    for host in ["X--shop.preview.test", "x--shop.preview.test' --evil", "", "a b"] {
        assert!(take_from(&data, Some(&images), &drawn, "http://127.0.0.1:8080", host).is_err(), "{host}");
    }
    assert!(take_from(&data, Some(&images), &drawn, "https://127.0.0.1:8443", HOST).is_err());
    assert!(drawn.ran.lock().unwrap().is_empty(), "Chrome is never handed a name it should not be");
}

#[test]
fn reads_the_routers_address_and_port() {
    assert_eq!(address("http://127.0.0.1:8080"), Ok(("127.0.0.1".to_owned(), 8080)));
    assert_eq!(address("http://127.0.0.1/"), Ok(("127.0.0.1".to_owned(), 80)));
    assert!(address("http://127.0.0.1:port").is_err());
    assert!(address("unix:/run/weft.sock").is_err());
    assert_eq!(quote("it's"), r"'it'\''s'");
}
