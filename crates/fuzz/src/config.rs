//! A repository's deploy files, as a build reads them: whatever a file holds, it reads or is refused with a message,
//! and the routes it gives are compiled and walked as the router would walk them. What is said of it, a deploy's
//! warnings and weft.sh's compatibility report, stays small whatever it holds: a file once had 149 MB said of 64 KB.
//! The report calls a `vercel.json` refused exactly when a deploy refuses it.

use weft_adapter_config_dockerfile::Dockerfile;
use weft_adapter_config_procfile::Procfile;
use weft_adapter_config_vercel::{
    BuildOutputApi, FeatureNote, MOST_NOTES, PlatformJson, VercelJson, analyze,
};
use weft_adapter_fakes::MemoryFiles;
use weft_adapter_frameworks::PackageJson;
use weft_domain::{DeploySpec, MOST_WARNINGS, RouteRequest, RouteTable};
use weft_ports::{ConfigSource, FrameworkDetector};

/// Where each source reads its file, picked by the first byte; the rest is the file.
const FILES: [&str; 6] =
    ["vercel.json", "platform.json", ".vercel/output/config.json", "Procfile", "Dockerfile", "package.json"];

/// The paths every spec that reads is walked with.
const PATHS: [&str; 6] =
    ["/", "/index.html", "/api/users/42", "/blog/2026/12/hello?draft=1", "/%2e%2e/etc", "//x"];

pub fn config_files(data: &[u8]) {
    let Some((&pick, file)) = data.split_first() else { return };
    let path = FILES[usize::from(pick) % FILES.len()];
    let files = MemoryFiles::from_bytes(&[(path, file)]);
    let spec = match path {
        "vercel.json" => VercelJson.load(&files),
        "platform.json" => PlatformJson.load(&files),
        ".vercel/output/config.json" => BuildOutputApi.load(&files),
        "Procfile" => Procfile.load(&files),
        "Dockerfile" => Dockerfile.load(&files),
        _ => {
            let _ = PackageJson.detect(&files, None);
            return;
        }
    };
    let refused = !matches!(&spec, Ok(Some(spec)) if RouteTable::compile(spec).is_ok());
    if let Ok(Some(spec)) = spec {
        assert!(spec.warnings.len() <= MOST_WARNINGS, "{} warnings", spec.warnings.len());
        for warning in &spec.warnings {
            assert!(short(&warning.key) && short(&warning.message), "a long warning: {warning:?}");
        }
        walk(&spec);
    }
    if path == "vercel.json"
        && let Ok(document) = serde_json::from_slice::<serde_json::Value>(file)
    {
        let report = analyze(&document);
        for notes in [&report.supported, &report.mapped, &report.warnings, &report.unsupported] {
            assert!(notes.len() <= MOST_NOTES, "{} notes", notes.len());
            assert!(notes.iter().all(|FeatureNote { path, message, .. }| short(path) && short(message)));
        }
        let stops = report.fatal.as_ref();
        assert!(stops.is_none_or(|FeatureNote { path, message, .. }| short(path) && short(message)));
        let unread = report.warnings.iter().any(|note| note.message.starts_with("too much to check"));
        assert!(unread || !document.is_object() || stops.is_some() == refused, "{refused}: {report:?}");
    }
}

/// No longer than a path of two names, each shown to a length, or a sentence.
fn short(said: &str) -> bool {
    said.chars().count() <= 501
}

/// Every path through the spec's routes, with files at every other path, as the router resolves a request.
fn walk(spec: &DeploySpec) {
    let exists = |path: &str| path.len().is_multiple_of(2);
    if let Ok(table) = RouteTable::compile(spec) {
        let headers = [("accept".to_owned(), "*/*".to_owned())];
        for path in PATHS {
            let request =
                RouteRequest { path, host: "shop.weft.app", headers: &headers, cookies: &[], query: &[] };
            let _ = table.resolve(&request, exists);
        }
    }
    if let Some(output) = &spec.output {
        let (routes, _) = output.compile();
        for path in PATHS {
            let _ = routes.resolve("GET", path, exists);
        }
    }
}
