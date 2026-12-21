//! `build-output.feature`: repositories whose build leaves `.vercel/output`, built and run by the real agent,
//! with the function host under the real Node. Running SvelteKit itself would fetch its packages from npm,
//! so the build script writes what `@sveltejs/adapter-vercel` writes: prerendered pages (one moved by an
//! override), cached assets, a Node function and the routes between them.

use cucumber::{given, then};

use crate::steps::builds::{answer, through_the_router};
use crate::world::Weft;

/// What the adapter writes beside its Node function.
#[derive(Clone, Copy)]
enum Extra<'a> {
    Nothing,
    /// An edge function at this path.
    Edge(&'a str),
    /// Middleware with a matcher that leaves out the immutable assets, as Next.js writes it (a look-ahead).
    Middleware,
    /// A Node function at this path that never answers.
    Stuck(&'a str),
    /// The root rendered on request, not prerendered: `/` routed to `dest: "/"`, which is `functions/index.func`.
    RenderedRoot,
    /// Blog posts rendered on request and kept for 60 seconds (ISR), as the adapter writes a route with `isr`: a
    /// link to the function named for the route, its prerender config, a route naming the page in the query, and the
    /// adapter's first route, whose transform takes a visitor's own `__pathname` away.
    Isr,
    /// Routes that match only some requests, by `has` and `missing`: Next.js's flight data for a request with its
    /// `rsc` header, a page named by the host, members' pages refused with no session, and a route whose condition's
    /// pattern the router cannot read; and a route that fills the project's variable it lists (decision 0154).
    Conditions,
    /// A function at `api/runtime` whose `.vc-config.json` gives it to Bun, and one at `api/node` to Node; or, `all`,
    /// every function given to Bun (decision 0159). Each says what runs it.
    Bun {
        all: bool,
    },
}

/// `config.json`, with a route to the edge function or the middleware when there is one.
fn config(extra: Extra<'_>) -> String {
    let (to_edge, middleware) = match extra {
        Extra::Nothing => (String::new(), ""),
        Extra::RenderedRoot => (r#"{"src": "^/?(?:/__data.json)?$", "dest": "/"},"#.to_owned(), ""),
        Extra::Isr => (
            r#"{"src": "^(/blog/[^/]+?)$", "dest": "/blog/[slug]?__pathname=$1"},"#.to_owned(),
            r#"{"src": ".*", "continue": true,
                "transforms": [{"type": "request.query", "op": "delete", "target": {"key": "__pathname"}}]},"#,
        ),
        Extra::Conditions => (
            r#"{"src": "^(/.*)$", "has": [{"type": "header", "key": "rsc"}], "dest": "/fn?flight=1"},
               {"src": "^/whose$", "has": [{"type": "host", "value": "(?<app>[a-z]+)-[a-z0-9]{8}\\.weft\\.test"}], "dest": "/fn?site=$app"},
               {"src": "^/members$", "missing": [{"type": "cookie", "key": "session", "value": "[a-z0-9]+"}], "status": 403},
               {"src": "^/odd$", "has": [{"type": "header", "key": "x-odd", "value": "(unclosed"}], "dest": "/fn?odd=1"},
               {"src": "^/named$", "dest": "/fn?name=$SITE_NAME&other=$OTHER", "env": ["SITE_NAME"]},"#
                .to_owned(),
            "",
        ),
        Extra::Bun { .. } => (r#"{"src": "^/api/(runtime|node)$", "dest": "/api/$1"},"#.to_owned(), ""),
        Extra::Edge(path) | Extra::Stuck(path) => {
            (format!(r#"{{"src": "^/{path}$", "dest": "/{path}"}},"#), "")
        }
        Extra::Middleware => (
            String::new(),
            r#"{"src": "^(?:\\/(_next\\/data\\/[^/]{1,}))?(?:\\/((?!_app\\/immutable|favicon.ico).*))(.json)?[\\/#\\?]?$",
                "middlewarePath": "_middleware", "override": true, "continue": true},"#,
        ),
    };
    format!(
        r#"{{"version": 3,
  "routes": [
    {{"src": "/_app/immutable/.+", "headers": {{"cache-control": "public, immutable, max-age=31536000"}}}},
    {middleware}
    {{"handle": "filesystem"}},
    {to_edge}
    {{"src": "/.*", "dest": "/fn"}}
  ],
  "overrides": {{"about.html": {{"path": "about"}}}}
}}"#
    )
}

/// An edge function as SvelteKit writes one: a web handler taking a request and a context.
const EDGE: &str =
    "export default (request, context) => new Response(`Edge at ${new URL(request.url).pathname}`);";

/// Next.js middleware as its edge runtime answers: a redirect, a refusal, a rewrite, or on with a new header.
const MIDDLEWARE: &str = "export default (request) => {
  const url = new URL(request.url);
  if (url.pathname === '/old') return Response.redirect(new URL('/about', url), 307);
  if (url.pathname === '/blocked' || url.pathname.startsWith('/_app/')) {
    return new Response('Blocked by middleware', { status: 403 });
  }
  if (url.pathname === '/beta') {
    return new Response(null, { headers: { 'x-middleware-rewrite': new URL('/about', url).href } });
  }
  return new Response(null, { headers: {
    'x-middleware-next': '1',
    'x-middleware-override-headers': 'x-greeting',
    'x-middleware-request-x-greeting': 'hello from middleware',
  } });
};";

/// The function an ISR route links to: it counts its renders, and renders the page the route names.
const RENDER: &str = "let renders = 0;
export default (req, res) => {
  renders += 1;
  const page = new URL(req.url, 'http://function').searchParams.get('__pathname');
  res.end(`Render ${renders} of ${page}`);
};";

/// A function that says what runs it: the stand-in Bun says it is Bun (`runtimes.rs`).
const RUNTIME: &str = "export default (req, res) =>
  res.end(`${process.env.WEFT_STAND_IN === 'bun' ? 'Bun' : 'Node'} at ${req.url}`);";

/// A Node function that takes the request and never answers it.
const STUCK: &str = "export default (req, res) => {};";

const FUNCTION: &str = "export default (req, res) => res.end(`Rendered by the function at ${req.url}` +
  (req.headers['x-greeting'] ? `, greeted ${req.headers['x-greeting']}` : ''));";

/// A shell script that writes the adapter's output, with its edge function or middleware.
fn build_script(extra: Extra<'_>) -> String {
    let out = ".vercel/output";
    let config = config(extra);
    let mut script = format!(
        "set -e\nmkdir -p {out}/static/_app/immutable {out}/functions/fn.func\n\
         cat > {out}/config.json <<'JSON'\n{config}\nJSON\n\
         echo 'Home, prerendered' > {out}/static/index.html\n\
         echo 'About, prerendered' > {out}/static/about.html\n\
         echo 'start()' > {out}/static/_app/immutable/start.js\n\
         echo '{{\"runtime\": \"nodejs22.x\", \"handler\": \"index.js\", \"launcherType\": \"Nodejs\"}}' \
           > {out}/functions/fn.func/.vc-config.json\n\
         echo '{{\"type\": \"module\"}}' > {out}/functions/fn.func/package.json\n\
         cat > {out}/functions/fn.func/index.js <<'JS'\n{FUNCTION}\nJS\n"
    );
    let (name, code, runtime) = match extra {
        Extra::Nothing | Extra::Conditions => return script,
        Extra::RenderedRoot => {
            script.push_str(&format!(
                "rm {out}/static/index.html\ncp -r {out}/functions/fn.func {out}/functions/index.func\n"
            ));
            return script;
        }
        Extra::Isr => {
            let (render, isr) =
                (format!("{out}/functions/render.func"), format!("{out}/functions/blog/[slug]"));
            let config = r#"{"expiration": 60, "allowQuery": ["__pathname"], "passQuery": true, "group": 1}"#;
            script.push_str(&format!(
                "mkdir -p {render} {out}/functions/blog\n\
                 cp {out}/functions/fn.func/.vc-config.json {out}/functions/fn.func/package.json {render}/\n\
                 cat > {render}/index.js <<'JS'\n{RENDER}\nJS\n\
                 ln -s ../render.func '{isr}.func'\n\
                 echo '{config}' > '{isr}.prerender-config.json'\n"
            ));
            return script;
        }
        Extra::Bun { all } => {
            let node = if all {
                script.push_str(&format!(
                    "sed -i 's/nodejs22.x/bun1.x/' {out}/functions/fn.func/.vc-config.json\n"
                ));
                None
            } else {
                Some(("api/node", "nodejs22.x"))
            };
            for (name, runtime) in std::iter::once(("api/runtime", "bun1.x")).chain(node) {
                script.push_str(&function_dir(out, name, runtime, RUNTIME));
            }
            return script;
        }
        Extra::Edge(edge) => (edge, EDGE, "edge"),
        Extra::Middleware => ("_middleware", MIDDLEWARE, "edge"),
        Extra::Stuck(path) => (path, STUCK, "nodejs22.x"),
    };
    script.push_str(&function_dir(out, name, runtime, code));
    script
}

/// The lines that write the function `name`, run by `runtime`, from `code`.
fn function_dir(out: &str, name: &str, runtime: &str, code: &str) -> String {
    let dir = format!("{out}/functions/{name}.func");
    format!(
        "mkdir -p {dir}\n\
         echo '{{\"runtime\": \"{runtime}\", \"entrypoint\": \"index.js\"}}' > {dir}/.vc-config.json\n\
         echo '{{\"type\": \"module\"}}' > {dir}/package.json\n\
         cat > {dir}/index.js <<'JS'\n{code}\nJS\n"
    )
}

/// The function host runs under Node, which every CI runner has. Without it these scenarios cannot pass, so
/// they say why rather than fail somewhere less clear.
pub(super) fn node_is_there() {
    let node = std::process::Command::new("node").arg("--version").output();
    assert!(
        node.is_ok_and(|out| out.status.success()),
        "build-output.feature runs the function host under Node 18 or later: install Node"
    );
}

fn adapter_vercel(world: &mut Weft, repo: String, extra: Extra<'_>) {
    node_is_there();
    let mut config = serde_json::json!({ "buildCommand": "sh build.sh" });
    if let Extra::Stuck(path) = extra {
        config["functions"] = serde_json::json!({ format!("{path}.js"): { "maxDuration": 1 } });
    }
    let config = config.to_string();
    let files = vec![("vercel.json".to_owned(), config), ("build.sh".to_owned(), build_script(extra))];
    world.repository = Some((repo, files));
}

#[given(regex = r"^the repository (\S+) is a SvelteKit app on adapter-auto$")]
fn a_sveltekit_app_on_adapter_auto(world: &mut Weft, repo: String) {
    // adapter-auto builds with its Vercel adapter only where `VERCEL` is set, and otherwise says so and builds
    // nothing; the install is a no-op, as installing SvelteKit would need the network.
    node_is_there();
    let auto = "if [ -z \"$VERCEL\" ]; then echo 'Could not detect a supported production environment'; exit 0; fi\n\
                sh build.sh\n";
    let package = serde_json::json!({
        "name": "shop",
        "private": true,
        "scripts": { "build": "sh auto.sh" },
        "devDependencies": { "@sveltejs/kit": "2.0.0", "@sveltejs/adapter-auto": "3.0.0" }
    });
    let files = vec![
        ("vercel.json".to_owned(), r#"{ "installCommand": "true" }"#.to_owned()),
        ("package.json".to_owned(), package.to_string()),
        ("auto.sh".to_owned(), auto.to_owned()),
        ("build.sh".to_owned(), build_script(Extra::RenderedRoot)),
    ];
    world.repository = Some((repo, files));
}

#[given(regex = r"^the repository (\S+) is a SvelteKit app built with its Vercel adapter$")]
fn a_sveltekit_app(world: &mut Weft, repo: String) {
    adapter_vercel(world, repo, Extra::Nothing);
}

#[given(
    regex = r#"^the repository (\S+) is a SvelteKit app built with its Vercel adapter, with an edge function at "([^"]+)"$"#
)]
fn a_sveltekit_app_with_an_edge_function(world: &mut Weft, repo: String, edge: String) {
    adapter_vercel(world, repo, Extra::Edge(&edge));
}

#[given(
    regex = r#"^the repository (\S+) is a SvelteKit app built with its Vercel adapter, with a function at "([^"]+)" that never answers, given 1 second in vercel.json$"#
)]
fn a_sveltekit_app_with_a_stuck_function(world: &mut Weft, repo: String, path: String) {
    adapter_vercel(world, repo, Extra::Stuck(&path));
}

#[given(regex = r"^the repository (\S+) is a SvelteKit app built with its Vercel adapter, with middleware$")]
fn a_sveltekit_app_with_middleware(world: &mut Weft, repo: String) {
    adapter_vercel(world, repo, Extra::Middleware);
}

#[given(
    regex = r"^the repository (\S+) is a SvelteKit app built with its Vercel adapter, with its blog posts kept for 60 seconds$"
)]
fn a_sveltekit_app_with_isr(world: &mut Weft, repo: String) {
    adapter_vercel(world, repo, Extra::Isr);
}

#[given(
    regex = r"^the repository (\S+) is a SvelteKit app built with its Vercel adapter, with routes that ask for a header, a host and a cookie, and one that fills a variable$"
)]
fn a_sveltekit_app_with_conditions(world: &mut Weft, repo: String) {
    adapter_vercel(world, repo, Extra::Conditions);
}

#[given(
    regex = r#"^the repository (\S+) is a SvelteKit app built with its Vercel adapter, with a function at "api/runtime" its output gives to Bun and one at "api/node" to Node$"#
)]
fn a_sveltekit_app_with_a_bun_function(world: &mut Weft, repo: String) {
    adapter_vercel(world, repo, Extra::Bun { all: false });
}

#[given(
    regex = r"^the repository (\S+) is a SvelteKit app built with its Vercel adapter, its every function given to Bun$"
)]
fn a_sveltekit_app_all_on_bun(world: &mut Weft, repo: String) {
    adapter_vercel(world, repo, Extra::Bun { all: true });
}

#[then(expr = "the router on that server answers {string} sent with {string} with {string}")]
async fn the_router_answers_a_request_sent_with(world: &mut Weft, url: String, header: String, body: String) {
    let (name, value) = header.split_once(": ").expect("a header is written `name: value`");
    let (status, _, said) = answer(world, &url, &[(name, value)]).await;
    assert_eq!((status, said.as_str()), (200, body.as_str()));
}

#[then(expr = "the router on that server answers {string} sent with {string} with status {int}")]
async fn the_router_answers_a_request_sent_with_status(
    world: &mut Weft,
    url: String,
    header: String,
    status: u16,
) {
    let (name, value) = header.split_once(": ").expect("a header is written `name: value`");
    assert_eq!(answer(world, &url, &[(name, value)]).await.0, status);
}

#[then(
    expr = "the router on that server answers {string} with {string}, which x-vercel-cache calls {string}"
)]
async fn the_router_answers_from_its_cache(world: &mut Weft, url: String, body: String, cache: String) {
    let (status, headers, said) = answer(world, &url, &[]).await;
    let called = headers.get("x-vercel-cache").and_then(|v| v.to_str().ok());
    assert_eq!((status, said.trim(), called), (200, body.as_str(), Some(cache.as_str())));
}

#[then(expr = "the router on that server answers {string} with status {int}")]
async fn the_router_answers_with_status(world: &mut Weft, url: String, status: u16) {
    assert_eq!(through_the_router(world, &url).await.0, status);
}

#[then(expr = "the router on that server answers {string} with status {int} and {string}")]
async fn the_router_answers_with_status_and(world: &mut Weft, url: String, status: u16, body: String) {
    assert_eq!(through_the_router(world, &url).await, (status, body));
}

#[then(expr = "the router on that server redirects {string} to {string}")]
async fn the_router_redirects(world: &mut Weft, url: String, location: String) {
    let location = super::hosts::scoped_text(world, &location).await;
    let (status, headers, _) = answer(world, &url, &[]).await;
    assert_eq!(status, 307);
    assert_eq!(headers.get("location").and_then(|v| v.to_str().ok()), Some(location.as_str()));
}
