//! `build-output.feature`: repositories whose build leaves `.vercel/output`, built and run by the real agent,
//! with the function host under the real Node. Running SvelteKit itself would fetch its packages from npm,
//! so the build script writes what `@sveltejs/adapter-vercel` writes: prerendered pages (one moved by an
//! override), cached assets, a Node function and the routes between them.

use cucumber::given;

use crate::world::Weft;

const CONFIG: &str = r#"{"version": 3,
  "routes": [
    {"src": "/_app/immutable/.+", "headers": {"cache-control": "public, immutable, max-age=31536000"}},
    {"handle": "filesystem"},
    {"src": "/.*", "dest": "/fn"}
  ],
  "overrides": {"about.html": {"path": "about"}}
}"#;

const FUNCTION: &str = "export default (req, res) => res.end(`Rendered by the function at ${req.url}`);";

/// A shell script that writes the adapter's output, and an edge function at `edge` if given.
fn build_script(edge: Option<&str>) -> String {
    let out = ".vercel/output";
    let mut script = format!(
        "set -e\nmkdir -p {out}/static/_app/immutable {out}/functions/fn.func\n\
         cat > {out}/config.json <<'JSON'\n{CONFIG}\nJSON\n\
         echo 'Home, prerendered' > {out}/static/index.html\n\
         echo 'About, prerendered' > {out}/static/about.html\n\
         echo 'start()' > {out}/static/_app/immutable/start.js\n\
         echo '{{\"runtime\": \"nodejs22.x\", \"handler\": \"index.js\", \"launcherType\": \"Nodejs\"}}' \
           > {out}/functions/fn.func/.vc-config.json\n\
         echo '{{\"type\": \"module\"}}' > {out}/functions/fn.func/package.json\n\
         cat > {out}/functions/fn.func/index.js <<'JS'\n{FUNCTION}\nJS\n"
    );
    if let Some(edge) = edge {
        script.push_str(&format!(
            "mkdir -p {out}/functions/{edge}.func\n\
             echo '{{\"runtime\": \"edge\", \"entrypoint\": \"index.js\"}}' > {out}/functions/{edge}.func/.vc-config.json\n"
        ));
    }
    script
}

/// The function host runs under Node, which every CI runner has. Without it these scenarios cannot pass, so
/// they say why rather than fail somewhere less clear.
fn node_is_there() {
    let node = std::process::Command::new("node").arg("--version").output();
    assert!(
        node.is_ok_and(|out| out.status.success()),
        "build-output.feature runs the function host under Node 18 or later: install Node"
    );
}

fn adapter_vercel(world: &mut Weft, repo: String, edge: Option<&str>) {
    node_is_there();
    let config = serde_json::json!({ "buildCommand": "sh build.sh" }).to_string();
    let files = vec![("vercel.json".to_owned(), config), ("build.sh".to_owned(), build_script(edge))];
    world.repository = Some((repo, files));
}

#[given(regex = r"^the repository (\S+) is a SvelteKit app built with its Vercel adapter$")]
fn a_sveltekit_app(world: &mut Weft, repo: String) {
    adapter_vercel(world, repo, None);
}

#[given(
    regex = r#"^the repository (\S+) is a SvelteKit app built with its Vercel adapter, with an edge function at "([^"]+)"$"#
)]
fn a_sveltekit_app_with_an_edge_function(world: &mut Weft, repo: String, edge: String) {
    adapter_vercel(world, repo, Some(&edge));
}
