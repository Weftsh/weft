//! A repository's deploy files, as a build reads them: whatever a file holds, it reads or is refused with a message,
//! and the routes it gives are compiled and walked as the router would walk them.

use weft_adapter_config_dockerfile::Dockerfile;
use weft_adapter_config_procfile::Procfile;
use weft_adapter_config_vercel::{BuildOutputApi, PlatformJson, VercelJson};
use weft_adapter_fakes::MemoryFiles;
use weft_adapter_frameworks::PackageJson;
use weft_domain::{DeploySpec, RouteRequest, RouteTable};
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
    if let Ok(Some(spec)) = spec {
        walk(&spec);
    }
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
