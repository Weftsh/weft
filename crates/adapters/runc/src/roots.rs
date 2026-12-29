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
/// app's (`env`, which names its `PATH`) and none of the server's folders, settings or runtimes; the resolver of the
/// network made for it, read-only, as a build has; the names of its services, where it reaches any; and `scratch` as
/// its `/tmp`.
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
    mounts.extend(crate::names::resolver(common));
    mounts.extend(crate::names::hosts(common));
    let mut document = config::document(common, process, root, mounts, None);
    if let Some(root) = document.get_mut("root").and_then(Value::as_object_mut) {
        root.insert("readonly".to_owned(), json!(false));
    }
    document
}

/// Where a build on a system is shown each certificate file the agent's settings name, which the setting then names: the
/// system's own folders on the way to the server's path may shut out the build's user, as Ruby's image keeps `/root` to
/// root alone, where a server may keep its proxy's certificates.
const CERTIFICATES: &str = "/weft/certificates";

/// A command of a build that runs on an image's system in place of the server's (decision 0158): its root is that
/// system's filesystem, read-only, which every such build shares; its checkout at `/weft/build`, its home and the
/// toolchain, as for any build; the certificate files the agent's settings name, read-only, in `CERTIFICATES`; the
/// resolver of the network made for it, read-only; the names of its services, where it is a release command that
/// reaches any; and `scratch` as its `/tmp`. Its `PATH` is the standard one,
/// after the programs' folders and the toolchain's; its other variables are the system's own and the build's
/// (`env`), over the agent's passed settings.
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
    let shown = |index: usize| Path::new(CERTIFICATES).join(format!("{index}.pem"));
    let moved = |name: &str, value: &str| {
        let index = common.certificates.iter().position(|path| path == Path::new(value));
        let certificate = crate::host::CERTIFICATE_FILES.contains(&name);
        index
            .filter(|_| certificate)
            .map_or_else(|| value.to_owned(), |index| shown(index).display().to_string())
    };
    // The system's locale over the agent's: an image has only the locales it was made with.
    let settings = crate::isolation::not_proxying_calls(common.passed);
    let passed =
        settings.iter().filter(|(name, _)| !named(name)).map(|(k, v)| format!("{k}={}", moved(k, v)));
    let env = own.into_iter().chain(passed).chain(given.iter().map(|(k, v)| format!("{k}={v}"))).collect();
    let process = config::process(common, args, env, &seen::inside(spec.checkout, spec.dir));
    let mut mounts = config::own_mounts(common, Some(scratch));
    mounts.extend(crate::names::resolver(common));
    mounts.extend(crate::names::hosts(common));
    mounts.extend(common.toolchain.iter().map(|path| config::programs(path)));
    let certificates = common.certificates.iter().enumerate();
    mounts.extend(certificates.map(|(index, path)| config::read_only_at(path, &shown(index))));
    // Last, so they sit over a `/tmp` they may be in.
    mounts.push(config::at_build(spec.checkout));
    if let Some(home) = spec.home {
        mounts.push(config::writable(home));
    }
    config::document(common, process, system, mounts, None)
}

#[cfg(test)]
#[path = "roots_tests.rs"]
mod tests;
