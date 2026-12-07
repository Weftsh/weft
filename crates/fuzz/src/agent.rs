//! What reaches an agent from outside its server: the control plane's answers and the router's load report, as JSON;
//! the sums a release is checked against; and a folder someone uploaded to deploy, as a gzipped tar.

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use flate2::Compression;
use flate2::write::GzEncoder;
use serde::Serialize;
use serde::de::DeserializeOwned;
use weft_agent::parsers::{listed_sum, unpack_upload};
use weft_contracts::agent::{Claimed, RouterLoad, RoutingTable, Upstreams};
use weft_contracts::agents::Update;
use weft_domain::DeploySpec;
use weft_testkit::TempDir;

/// Whatever the bytes, each message reads or is refused; and one that reads is written and read back as itself, so
/// what the agent keeps of it (a routing table on disk, a spec beside a build) means what it was sent.
pub fn agent_protocol(data: &[u8]) {
    round_trip::<Claimed>(data);
    round_trip::<RoutingTable>(data);
    round_trip::<Upstreams>(data);
    round_trip::<RouterLoad>(data);
    round_trip::<Update>(data);
    round_trip::<DeploySpec>(data);
    if let Some(hash) = listed_sum(data, "weft-agent-x86_64-linux.tar.gz") {
        assert!(hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()), "{hash:?} is not a sum");
    }
}

fn round_trip<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(data: &[u8]) {
    let Ok(read) = serde_json::from_slice::<T>(data) else { return };
    let written = serde_json::to_vec(&read).unwrap();
    let again: T = serde_json::from_slice(&written).unwrap();
    assert_eq!(again, read, "{}", std::any::type_name::<T>());
}

/// Whatever an uploaded archive holds, unpacking it writes only into the deploy's folder: nothing beside it, nothing
/// through `..`, an absolute path or a link, and no file that runs as its owner.
pub fn upload_archive(data: &[u8]) {
    let case = TempDir::new("weft-fuzz-upload");
    let beside = case.path().join("beside");
    std::fs::create_dir_all(&beside).unwrap();
    std::fs::write(beside.join("kept"), "kept").unwrap();
    let archive = case.path().join("upload.tar.gz");
    let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
    gz.write_all(data).unwrap();
    std::fs::write(&archive, gz.finish().unwrap()).unwrap();
    let folder = case.path().join("folder");
    let _ = unpack_upload(&archive, &folder);
    let mut left: Vec<String> = std::fs::read_dir(case.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert!(
        left == ["beside", "upload.tar.gz"] || left == ["beside", "folder", "upload.tar.gz"],
        "left beside the folder: {left:?}"
    );
    let beside_now: Vec<_> = std::fs::read_dir(&beside).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(beside_now, ["kept"]);
    assert_eq!(std::fs::read_to_string(beside.join("kept")).unwrap(), "kept");
    no_set_ids(&folder);
}

fn no_set_ids(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries {
        let entry = entry.unwrap();
        let meta = std::fs::symlink_metadata(entry.path()).unwrap();
        assert_eq!(meta.permissions().mode() & 0o7000, 0, "{:?} keeps a set-id bit", entry.path());
        if meta.is_dir() {
            no_set_ids(&entry.path());
        }
    }
}
