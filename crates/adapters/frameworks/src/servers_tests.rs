//! The servers a framework's build runs as, where Vercel runs them another way: Next.js on the port Weft gives it, and
//! Hydrogen 2's Oxygen worker as Vercel's Remix builder serves it.

use super::*;

#[test]
fn runs_nextjs_on_the_port_weft_gives_it_whatever_port_its_start_script_names() {
    let docs = r#"{"dependencies":{"next":"16"},"scripts":{"start":"next start --port 3001"}}"#;
    assert_eq!(web(&detect(&[("package.json", docs), ("pnpm-lock.yaml", "")])), Some("pnpm exec next start"));
}

/// Hydrogen 2 as the vercel/vercel repository's `examples/hydrogen-2` has it: Remix's classic compiler, building an
/// Oxygen worker.
const HYDROGEN: &str = r#"{"type":"module","scripts":{"build":"shopify hydrogen build","dev":"shopify hydrogen dev"},
    "dependencies":{"@remix-run/react":"1.15.0","@shopify/hydrogen":"2023.1.6","@shopify/remix-oxygen":"1.0.4"},
    "devDependencies":{"@remix-run/dev":"1.15.0","@shopify/cli-hydrogen":"4.0.9"}}"#;

#[test]
fn serves_hydrogens_oxygen_worker_through_wefts_host_after_its_client_files() {
    let preset = detect(&[("package.json", HYDROGEN), ("pnpm-lock.yaml", "")]);
    assert_eq!(preset.build.framework.as_deref(), Some("hydrogen"), "not Remix, which it is built on");
    assert_eq!(preset.build.build_command.as_deref(), Some("pnpm run build"));
    assert_eq!(web(&preset), Some("node .weft/server-host.mjs dist/worker/index.js --oxygen"));
    assert_eq!(output(&preset), Some("dist/client"));
}

#[test]
fn builds_hydrogen_with_shopifys_command_and_finds_its_worker_where_vite_puts_it() {
    let unscripted = r#"{"type":"module","dependencies":{"@shopify/remix-oxygen":"2"}}"#;
    let preset = detect(&[("package.json", unscripted), ("vite.config.ts", "export default {}")]);
    assert_eq!(preset.build.build_command.as_deref(), Some("npx shopify hydrogen build"));
    assert_eq!(web(&preset), Some("node .weft/server-host.mjs dist/server/index.js --oxygen"));
    let named = named(&[("package.json", r#"{"name":"store"}"#)], "hydrogen");
    assert_eq!(web(&named), Some("node .weft/server-host.mjs dist/worker/index.js --oxygen"));
}
