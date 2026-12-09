//! The configs of build commands whose root is not the empty one every other container starts from: an image's
//! filesystem, a copy a command run against an app built from a Dockerfile may change (decision 0083), and a system's,
//! read-only, which a build runs on in place of the server's (decision 0158).

use std::path::Path;

use serde_json::{Value, json};
use weft_ports::CommandSpec;

use crate::config::{self, Common};
use crate::seen;

/// A command run against an app built from a Dockerfile (decision 0083): its root is the image's filesystem, a copy
/// it may change, run by the image's own `sh`, in the image's working directory, with the image's variables and the
/// app's (`env`, which names its `PATH`) and none of the server's folders, settings or runtimes; the server's
/// resolver, read-only, since it shares the server's network as a build does; and `scratch` as its `/tmp`.
pub(crate) fn image(
    common: &Common<'_>,
    spec: &CommandSpec<'_>,
    args: Value,
    root: &Path,
    scratch: &Path,
) -> Value {
    let inside = spec.dir.strip_prefix(root).unwrap_or_else(|_| Path::new(""));
    let cwd = Path::new("/").join(inside);
    let own = [("HOME", "/tmp"), ("TMPDIR", "/tmp")].map(|(k, v)| format!("{k}={v}"));
    let env = own.into_iter().chain(spec.env.iter().map(|(k, v)| format!("{k}={v}"))).collect();
    let process = config::process(common, args, env, &cwd);
    let mut mounts = config::own_mounts(common, Some(scratch));
    let resolver = Path::new("/etc/resolv.conf");
    if resolver.exists() {
        mounts.push(config::read_only(resolver));
    }
    let mut document = config::document(common, process, root, mounts, None);
    if let Some(root) = document.get_mut("root").and_then(Value::as_object_mut) {
        root.insert("readonly".to_owned(), json!(false));
    }
    document
}

/// A command of a build that runs on an image's system in place of the server's (decision 0158): its root is that
/// system's filesystem, read-only, which every such build shares; its checkout at `/weft/build`, its home, the
/// toolchain and the certificate files the agent's settings name, as for any build; the server's resolver, read-only;
/// and `scratch` as its `/tmp`. Its `PATH` is the standard one, after the programs' folders and the toolchain's; its other
/// variables are the system's own and the build's (`env`), over the agent's passed settings.
pub(crate) fn system(
    common: &Common<'_>,
    spec: &CommandSpec<'_>,
    args: Value,
    system: &Path,
    scratch: &Path,
) -> Value {
    let given: Vec<(String, String)> =
        spec.env.iter().map(|(name, value)| (name.clone(), seen::named(spec.checkout, value))).collect();
    let named = |name: &str| given.iter().any(|(given, _)| given == name);
    let folders = spec
        .programs
        .iter()
        .map(|folder| seen::inside(spec.checkout, folder))
        .chain(common.toolchain.iter().map(|tool| tool.join("bin")));
    let path = folders.map(|folder| format!("{}:", folder.display())).collect::<String>();
    let home = spec.home.map_or_else(|| "/tmp".to_owned(), |home| home.display().to_string());
    let own = [format!("PATH={path}{}", config::PATH), format!("HOME={home}"), "TMPDIR=/tmp".to_owned()];
    // The system's locale over the agent's: an image has only the locales it was made with.
    let passed = common.passed.iter().filter(|(name, _)| !named(name));
    let env = own.into_iter().chain(passed.chain(&given).map(|(k, v)| format!("{k}={v}"))).collect();
    let process = config::process(common, args, env, &seen::inside(spec.checkout, spec.dir));
    let mut mounts = config::own_mounts(common, Some(scratch));
    let resolver = Path::new("/etc/resolv.conf");
    if resolver.exists() {
        mounts.push(config::read_only(resolver));
    }
    mounts.extend(common.toolchain.iter().map(|path| config::programs(path)));
    mounts.extend(common.certificates.iter().map(|path| config::read_only(path)));
    // Last, so they sit over a `/tmp` they may be in.
    mounts.push(config::at_build(spec.checkout));
    if let Some(home) = spec.home {
        mounts.push(config::writable(home));
    }
    config::document(common, process, system, mounts, None)
}
