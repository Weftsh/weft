//! `api-functions.feature`: repositories made for Vercel with their functions in `api/`, found as Vercel finds them,
//! built and run by the real agent, each function called by the real function host under the real Node, or by the
//! server host beside a server made for Vercel (decision 0136).

use cucumber::gherkin::Step;
use cucumber::{given, then};

use crate::steps::builds::send;
use crate::world::Weft;

/// A file of a repository, by its path.
fn file(path: &str, body: &str) -> (String, String) {
    (path.to_owned(), body.to_owned())
}

/// A function in `path` as a person writes it for Vercel, in the language its extension names.
fn function(path: &str) -> (String, String) {
    let body = match path.rsplit_once('.').map(|(_, extension)| extension) {
        Some("py") => {
            "from http.server import BaseHTTPRequestHandler\n\nclass handler(BaseHTTPRequestHandler):\n    pass\n"
        }
        Some("ts") => {
            "export default function handler(req: any, res: any) {\n  res.send('from TypeScript');\n}\n"
        }
        _ => "module.exports = (req, res) => res.send(`Hello, ${req.query.name ?? 'stranger'}`);\n",
    };
    file(path, body)
}

#[given(regex = r"^the repository (\S+) is a site with Node functions in api/$")]
fn a_site_with_functions(world: &mut Weft, repo: String) {
    crate::steps::build_output::node_is_there();
    let files = vec![
        file("index.html", "The shop\n"),
        // CommonJS, with a module of its own beside it that is not a function.
        file(
            "api/hello.js",
            "const greet = require('./_greet.js');\nmodule.exports = (req, res) => res.status(200).send(greet(req.query.name));\n",
        ),
        file("api/_greet.js", "module.exports = (name) => `Hello, ${name ?? 'stranger'}`;\n"),
        // A dynamic segment, which comes to the function in its query.
        file(
            "api/users/[id].mjs",
            "export default function handler(req, res) {\n  res.json({ id: req.query.id, tab: req.query.tab });\n}\n",
        ),
        // A web-standard handler, one per method.
        file(
            "api/time.mjs",
            "export function GET(request) {\n  return new Response(`GET ${new URL(request.url).pathname}`);\n}\n",
        ),
        file("api/echo.mjs", "export default (req, res) => res.json({ got: req.body });\n"),
        // An edge function, and one that starts a server of its own in place of exporting a handler.
        file(
            "api/edge.mjs",
            "export const config = { runtime: 'edge' };\nexport default (request) => new Response(`Edge at ${new URL(request.url).pathname}`);\n",
        ),
        file(
            "api/own-server.mjs",
            "import http from 'node:http';\nhttp.createServer((req, res) => res.end('From its own server')).listen(3000);\n",
        ),
    ];
    world.repository = Some((repo, files));
}

/// A site whose functions say which runtime started them: the stand-in Bun marks its processes (`runtimes.rs`), as
/// nothing else does; with the vercel.json given.
#[given(
    regex = r"^the repository (\S+) is a site whose functions in api/ say what runs them, and its vercel\.json says$"
)]
fn a_site_with_functions_that_say_their_runtime(world: &mut Weft, repo: String, step: &Step) {
    let vercel = step.docstring.clone().expect("the vercel.json, in a \"\"\" block");
    let runtime = "const runtime = () => (process.env.WEFT_STAND_IN === 'bun' ? 'Bun' : 'Node');\n";
    let files = vec![
        file("index.html", "The shop\n"),
        file("vercel.json", vercel.trim()),
        file("api/runtime.js", &format!("{runtime}module.exports = (req, res) => res.send(runtime());\n")),
        file(
            "api/users/[id].mjs",
            &format!(
                "{runtime}export default (req, res) => res.json({{ id: req.query.id, on: runtime() }});\n"
            ),
        ),
    ];
    world.repository = Some((repo, files));
}

#[given(regex = r"^it has Node functions in api/ beside it$")]
fn functions_beside_a_server(world: &mut Weft) {
    let Some((_, files)) = world.repository.as_mut() else { panic!("no repository to add functions to") };
    files.extend([
        file(
            "api/hello.js",
            "const greet = require('./_greet.js');\nmodule.exports = (req, res) => res.send(greet(req.query.name));\n",
        ),
        file("api/_greet.js", "module.exports = (name) => `Hello, ${name ?? 'stranger'}`;\n"),
        file(
            "api/users/[id].mjs",
            "export default function handler(req, res) {\n  res.json({ id: req.query.id });\n}\n",
        ),
    ]);
}

#[given(regex = r#"^the repository (\S+) has the functions "([^"]+)" and "([^"]+)"$"#)]
fn a_repository_with_functions(world: &mut Weft, repo: String, first: String, second: String) {
    crate::steps::build_output::node_is_there();
    world.repository =
        Some((repo, vec![file("index.html", "The shop\n"), function(&first), function(&second)]));
}

#[then(regex = r#"^a POST of (.+) as JSON to "([^"]+)" is answered (\d+) with "(.*)"$"#)]
async fn a_post_is_answered(world: &mut Weft, body: String, url: String, status: u16, said: String) {
    let (answered, _, text) = send(world, "POST", &url, &[("content-type", "application/json")], &body).await;
    assert_eq!((answered, text), (status, said));
}
