//! `smoke-tests.feature`: the agent smoke-tests each preview it built once its routing table routes it there
//! (decision 0084), through the scenario's real router. Chrome is played by `Chrome`, which opens the page the agent
//! hands it as Chrome would, grant and redirect and all, and draws what the page said into a PNG.

use std::sync::Arc;
use std::time::Duration;

use cucumber::{given, then, when};
use weft_adapter_process::ShellRunner;
use weft_contracts::RouteEnvironment;
use weft_domain::{ImageConfig, SCREENSHOT_PATH};
use weft_ports::{
    Clock, CommandError, CommandOutcome, CommandRunner, CommandSpec, ImageBuild, ImageBuildError,
    ImageBuilder,
};

use super::builds::{answer, answer_as};
use crate::world::Weft;

/// The image every scenario's server takes screenshots with: `ChromeImages` builds it.
pub(super) const IMAGE: &str = "chrome:features";
const CHROME_TAG: &str = "localhost/weft-smoke-chrome";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

/// The scenario's image builder: Chrome's image runs `chrome`, and every other image is built as the fakes build it.
pub(super) struct ChromeImages;

impl ImageBuilder for ChromeImages {
    fn build(&self, build: &ImageBuild<'_>) -> Result<ImageConfig, ImageBuildError> {
        let image = weft_adapter_fakes::FakeImageBuilder.build(build)?;
        if build.tag == CHROME_TAG {
            return Ok(ImageConfig { entrypoint: vec!["chrome".to_owned()], ..image });
        }
        Ok(image)
    }
}

/// The scenario's command runner: Chrome, run in its image's copy, and `sh` for everything else.
pub(super) struct Chrome;

impl CommandRunner for Chrome {
    fn run(&self, spec: &CommandSpec<'_>) -> Result<CommandOutcome, CommandError> {
        match spec.image_root {
            Some(root) if spec.command.contains("'--screenshot=/") => Ok(draw(spec.command, root)),
            _ => ShellRunner.run(spec),
        }
    }
}

/// Opens the page the command names as Chrome would (by the address its resolver rule gives the name, with the grant
/// in its address, then the redirect the router answers with its cookie), and leaves a PNG of what it said.
fn draw(command: &str, root: &std::path::Path) -> CommandOutcome {
    let words = words(command);
    let flag = |name: &str| words.iter().find_map(|word| word.strip_prefix(name));
    let (Some(rule), Some(shot), Some(url)) =
        (flag("--host-resolver-rules=MAP "), flag("--screenshot=/"), words.last())
    else {
        return outcome(false, &format!("chrome: cannot read {command}"));
    };
    let Some((_, address)) = rule.split_once(' ') else { return outcome(false, "chrome: no address") };
    let Some((host, path)) = url.strip_prefix("http://").and_then(|rest| rest.split_once('/')) else {
        return outcome(false, &format!("chrome: cannot open {url}"));
    };
    let port = host.split_once(':').map_or("80", |(_, port)| port);
    let http: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(10)))
        .build()
        .into();
    let get = |path: &str, cookie: Option<&str>| {
        let mut request = http.get(format!("http://{address}:{port}{path}")).header("host", host);
        if let Some(cookie) = cookie {
            request = request.header("cookie", cookie);
        }
        request.call().map_err(|e| e.to_string())
    };
    let kept = get(&format!("/{path}"), None).and_then(|response| {
        let header = |name: &str| {
            response.headers().get(name).and_then(|value| value.to_str().ok()).map(str::to_owned)
        };
        match (response.status().as_u16(), header("location"), header("set-cookie")) {
            (303, Some(to), Some(cookie)) => Ok((to, cookie.split(';').next().unwrap_or("").to_owned())),
            (status, ..) => Err(format!("the router answered the grant with {status}")),
        }
    });
    let page = kept.and_then(|(to, cookie)| {
        let mut response = get(&to, Some(&cookie))?;
        response.body_mut().read_to_string().map_err(|e| e.to_string())
    });
    match page {
        Ok(said) => match std::fs::write(root.join(shot), [PNG, said.as_bytes()].concat()) {
            Ok(()) => outcome(true, ""),
            Err(error) => outcome(false, &format!("chrome: {error}")),
        },
        Err(why) => outcome(false, &format!("chrome: {why}")),
    }
}

/// The words of a line made of single-quoted words, as `sh` reads them.
fn words(line: &str) -> Vec<String> {
    let (mut words, mut word, mut quoted, mut any, mut escaped) =
        (Vec::new(), String::new(), false, false, false);
    for c in line.chars() {
        match c {
            c if escaped => (word, escaped) = (word + &c.to_string(), false),
            '\'' => (quoted, any) = (!quoted, true),
            ' ' if !quoted => {
                if any {
                    words.push(std::mem::take(&mut word));
                }
                any = false;
            }
            '\\' if !quoted => (escaped, any) = (true, true),
            c => (word, any) = (word + &c.to_string(), true),
        }
    }
    if any {
        words.push(word);
    }
    words
}

fn outcome(succeeded: bool, said: &str) -> CommandOutcome {
    CommandOutcome {
        succeeded,
        exit_code: Some(i32::from(!succeeded)),
        timed_out: false,
        output_tail: said.to_owned(),
    }
}

#[given(regex = r"^the repository (\S+) is an app that answers every request with status 500$")]
fn an_app_that_fails(world: &mut Weft, repo: String) {
    let server = r#"import http.server, os

class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        body = b"broken"
        self.send_response(500)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass

http.server.ThreadingHTTPServer(("127.0.0.1", int(os.environ["PORT"])), Handler).serve_forever()
"#;
    let files = vec![
        ("Procfile".to_owned(), "web: python3 server.py\n".to_owned()),
        ("server.py".to_owned(), server.to_owned()),
    ];
    world.repository = Some((repo, files));
}

#[when("the server smoke-tests its new previews")]
async fn the_server_smoke_tests(world: &mut Weft) {
    the_server_requests_their_front_pages(world).await;
    chrome_has_drawn_them(world).await;
}

#[when("the server has requested its new previews' front pages, and Chrome has drawn none of them yet")]
async fn the_server_requests_their_front_pages(world: &mut Weft) {
    // The server's clock is brought to the control plane's, which the router tells time by, so its grant holds there.
    let (ours, theirs) = (world.server_clock.clone(), world.clock.clone());
    if let (Some(ours), Some(theirs)) = (ours, theirs) {
        ours.advance(Duration::from_millis(theirs.now().as_millis().saturating_sub(ours.now().as_millis())));
    }
    let agent = Arc::clone(world.agent.as_ref().expect("no server is connected"));
    tokio::task::spawn_blocking(move || {
        // A turn brings its routing table up to date, now routing what it built; no job is waiting.
        assert_eq!(agent.run_once().unwrap(), None);
        agent.smoke_test_previews()
    })
    .await
    .unwrap();
}

#[when("Chrome has drawn them")]
async fn chrome_has_drawn_them(world: &mut Weft) {
    let agent = Arc::clone(world.agent.as_ref().expect("no server is connected"));
    tokio::task::spawn_blocking(move || agent.photograph_previews()).await.unwrap();
}

#[then(regex = r"^pull request #(\d+) has one comment from Weft showing the preview's screenshot$")]
async fn a_comment_showing_the_screenshot(world: &mut Weft, number: u64) {
    let comments = super::pull_requests::comments_once(world, number, |c| {
        c.len() == 1 && c[0].contains(SCREENSHOT_PATH)
    })
    .await;
    assert_eq!(comments.len(), 1, "#{number} has {comments:#?}");
    // `[![The preview's front page](https://<host>/_weft/screenshots/<token>.png)](https://<host>)`
    let picture = comments[0]
        .split("](https://")
        .find_map(|part| part.split_once(')').map(|(address, _)| address).filter(|a| a.ends_with(".png")))
        .unwrap_or_else(|| panic!("no screenshot in {}", comments[0]));
    assert!(picture.contains(SCREENSHOT_PATH), "{picture}");
    world.screenshot = Some(picture.to_owned());
}

#[then("the router on that server serves the screenshot as a PNG to someone who has not signed in")]
async fn the_router_serves_the_screenshot(world: &mut Weft) {
    let address = world.screenshot.clone().expect("no comment showed a screenshot");
    let (status, headers, body) = answer(world, &address, &[]).await;
    assert_eq!(status, 200, "{address}: {body}");
    assert_eq!(headers.get("content-type").map(|v| v.to_str().unwrap()), Some("image/png"));
    // The picture is of the page its server opened past the preview's sign-in, as Chrome is played here.
    assert!(body.contains("PNG") && body.contains("hello at /"), "{body}");
}

/// The host the server's routing table routes its preview on.
fn preview_host(world: &Weft) -> String {
    let data = world.agent_data.as_ref().expect("no server is connected").path();
    let table: weft_contracts::RoutingTable =
        serde_json::from_slice(&std::fs::read(data.join("routes.json")).unwrap()).unwrap();
    let route = table.routes.iter().find(|route| route.environment == RouteEnvironment::Preview);
    route.expect("no preview is routed here").host.clone()
}

#[then("the router on that server answers 404 for a screenshot address it never made")]
async fn the_router_answers_404(world: &mut Weft) {
    let host = preview_host(world);
    let shots = world.agent_data.as_ref().unwrap().path().join(weft_contracts::SCREENSHOTS_DIR);
    assert!(std::fs::read_dir(shots).is_ok_and(|mut d| d.next().is_some()), "it took no screenshot at all");
    let made_up = format!("{host}{SCREENSHOT_PATH}{}.png", "0123456789abcdef".repeat(2));
    let (status, _, body) = answer(world, &made_up, &[]).await;
    assert_eq!(status, 404, "{body}");
}

#[then(regex = r#"^a program asking for "([^"]+)" with a grant the server did not make gets status (\d+)$"#)]
async fn a_forged_grant(world: &mut Weft, url: String, expected: u16) {
    let now = world.clock.as_ref().expect("the control plane is not running").now().as_millis() / 1_000;
    // From the server itself, so only the grant's signature stands between the program and the preview.
    let from = std::net::SocketAddr::from(([127, 0, 0, 1], 49_152));
    let forged = format!("{url}?{}={}.{}", weft_contracts::SMOKE_GRANT_PARAM, now + 60, "ab".repeat(32));
    let (status, _, body) = answer_as(world, from, &forged, &[]).await;
    assert_eq!(status, expected, "{body}");
}

#[then("a thread that needs 10 ms is done within 20 ms")]
fn a_thread_is_done_in_time(_: &mut Weft) {
    let (done, wait) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(10));
        done.send(()).unwrap();
    });
    wait.recv_timeout(std::time::Duration::from_millis(20)).expect("not done within 20 ms");
}
