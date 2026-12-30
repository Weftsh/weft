use std::io::{BufRead, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use weft_application::{BuildRequest, BuildTools, run_build};
use weft_testkit::own_authority::OwnAuthority;
use weft_testkit::{TempDir, traced};

use super::*;

/// A folder packed as the CLI packs one, under `build/`: its archive's bytes.
fn packed(files: &[(&str, &str)]) -> Vec<u8> {
    let dir = TempDir::new("folder-packed");
    let folder = dir.path().join("site");
    for (path, text) in files {
        let path = folder.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let archive = dir.path().join("site.tar.gz");
    crate::archive::pack_folder(&folder, &archive).unwrap();
    std::fs::read(archive).unwrap()
}

fn described(archive: &[u8]) -> FolderArchive {
    let bytes = u64::try_from(archive.len()).unwrap();
    FolderArchive { url: String::new(), bytes, sha256: weft_adapter_crypto::sha256_hex(archive) }
}

/// Answers one request with `body`, and keeps the request's head: the URL to ask, and the head once asked.
fn serve_once(status: u16, body: Vec<u8>) -> (String, Arc<Mutex<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let head = Arc::new(Mutex::new(String::new()));
    let seen = head.clone();
    std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap() > 2 {
            seen.lock().unwrap().push_str(&line);
            line.clear();
        }
        let mut stream = stream;
        let answer =
            format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
        stream.write_all(answer.as_bytes()).unwrap();
        stream.write_all(&body).unwrap();
    });
    (url, head)
}

fn client(base: &str, data: &Path) -> Client {
    Client::new(base, "agent-token-for-tests", "srv_1", (None, None), None, data)
}

/// Fetches `archive` as the build server does, into `into`, with the log's lines.
fn fetch(
    client: &Client,
    archive: &FolderArchive,
    root: Option<&RootDirectory>,
    into: &Path,
) -> (Result<String, SourceError>, Vec<String>) {
    let said = Mutex::new(Vec::new());
    let say = |line: &str| said.lock().unwrap().push(line.to_owned());
    let source = FolderSource { client, archive, root, say: &say };
    let repo = RepoRef::parse("acme/shop").unwrap();
    let fetched = source.fetch(&repo, "main", None, None, into).map(|fetched| fetched.commit);
    (fetched, said.into_inner().unwrap())
}

fn read(path: PathBuf) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

#[test]
fn fetches_a_folder_from_the_bucket_by_its_url_alone_and_unpacks_it_in_place_of_a_clone() {
    let dir = TempDir::new("folder-bucket");
    let archive = packed(&[("Procfile", "web: python3 server.py\n"), ("public/index.html", "hello")]);
    let (url, head) = serve_once(200, archive.clone());
    let described =
        FolderArchive { url: format!("{url}/uploads/upl_1?X-Amz-Signature=abc"), ..described(&archive) };
    let into = dir.path().join("checkout");
    let (fetched, said) = fetch(&client("http://127.0.0.1:9", dir.path()), &described, None, &into);
    assert_eq!(fetched, Ok(String::new()), "no commit");
    assert_eq!(read(into.join("public/index.html")), "hello");
    assert_eq!(said, ["unpacked the folder uploaded for this deploy: 2 files"]);
    let head = head.lock().unwrap().to_ascii_lowercase();
    assert!(head.starts_with("get /uploads/upl_1?x-amz-signature=abc "), "{head}");
    assert!(!head.contains("authorization"), "the agent's token never goes to the bucket: {head}");
    assert!(!dir.path().join(".checkout.upload.tar.gz").exists(), "the archive is not kept once unpacked");
}

/// #2226: such an agent came online, and then failed at the bucket.
#[test]
fn fetches_a_folder_from_a_bucket_behind_a_certificate_that_only_the_named_authority_holds() {
    let dir = TempDir::new("folder-own-authority");
    let archive = packed(&[("index.html", "hello")]);
    let bucket = OwnAuthority::before(&serve_once(200, archive.clone()).0);
    let described =
        FolderArchive { url: format!("{}/upl_1?X-Amz-Signature=abc", bucket.url), ..described(&archive) };
    let mut client = client("http://127.0.0.1:9", dir.path());
    client.trusts_too(Some(bucket.file()));
    let into = dir.path().join("checkout");
    assert_eq!(fetch(&client, &described, None, &into).0, Ok(String::new()));
    assert_eq!(read(into.join("index.html")), "hello");
    assert_eq!(bucket.reached(), ["GET /upl_1?X-Amz-Signature=abc"]);
}

#[test]
fn a_bucket_whose_certificate_nobody_named_holds_sees_no_request_and_its_signed_url_is_not_told() {
    let dir = TempDir::new("folder-refused");
    let (bucket, another) =
        (OwnAuthority::start(|_| (200, "a folder")), OwnAuthority::start(|_| (200, "{}")));
    let missing = dir.path().join("missing.pem");
    let elsewhere = bucket.url.replace("127.0.0.1", "localhost");
    for (url, file, says) in [
        (&bucket.url, None, String::new()),
        (&bucket.url, Some(another.file()), another.file().display().to_string()),
        (&bucket.url, Some(missing.clone()), missing.display().to_string()),
        (&elsewhere, Some(bucket.file()), "not valid for name".to_owned()),
    ] {
        let url = format!("{url}/upl_1?X-Amz-Signature=abc");
        let described = FolderArchive { url, bytes: 10, sha256: "0".repeat(64) };
        let mut client = client("http://127.0.0.1:9", dir.path());
        client.trusts_too(file);
        let ((fetched, said), events) =
            traced(|| fetch(&client, &described, None, &dir.path().join("checkout")));
        let Err(SourceError::Failed(why)) = fetched else { panic!("{fetched:?}") };
        assert!(why.contains("UnknownIssuer") && why.contains(&says), "{why}");
        let told = format!("{why} {said:?} {events:?}");
        assert!(!told.contains("X-Amz-Signature") && !told.contains("upl_1"), "{told}");
    }
    assert_eq!(bucket.reached(), [""; 0]);
}

#[test]
fn a_missing_file_of_authorities_stops_no_fetch_that_does_not_need_it() {
    let dir = TempDir::new("folder-unneeded");
    let archive = packed(&[("index.html", "home")]);
    let (url, _) = serve_once(200, archive.clone());
    let described = FolderArchive { url: format!("{url}/upl_1"), ..described(&archive) };
    let mut client = client("http://127.0.0.1:9", dir.path());
    client.trusts_too(Some(dir.path().join("missing.pem")));
    assert_eq!(fetch(&client, &described, None, &dir.path().join("checkout")).0, Ok(String::new()));
}

#[test]
fn fetches_a_folder_the_control_plane_holds_with_the_agents_own_token() {
    let dir = TempDir::new("folder-control-plane");
    let archive = packed(&[("index.html", "home")]);
    let (base, head) = serve_once(200, archive.clone());
    let described = FolderArchive { url: "/v1/agent/uploads/upl_1".to_owned(), ..described(&archive) };
    let into = dir.path().join("checkout");
    let (fetched, _) = fetch(&client(&base, dir.path()), &described, None, &into);
    assert_eq!(fetched, Ok(String::new()));
    assert_eq!(read(into.join("index.html")), "home");
    let head = head.lock().unwrap().clone();
    assert!(head.starts_with("GET /v1/agent/uploads/upl_1 "), "{head}");
    assert!(head.to_ascii_lowercase().contains("authorization: bearer agent-token-for-tests"), "{head}");
}

#[test]
fn says_why_when_the_control_plane_no_longer_holds_the_folder() {
    let dir = TempDir::new("folder-gone");
    let refused = br#"{"code":"not_found","message":"the folder uploaded as upl_1 is not here: deploy the folder again"}"#;
    let (base, _) = serve_once(404, refused.to_vec());
    let described =
        FolderArchive { url: "/v1/agent/uploads/upl_1".to_owned(), bytes: 10, sha256: "0".repeat(64) };
    let (fetched, _) = fetch(&client(&base, dir.path()), &described, None, &dir.path().join("checkout"));
    let Err(SourceError::Failed(why)) = fetched else { panic!("{fetched:?}") };
    assert_eq!(why, "the folder uploaded as upl_1 is not here: deploy the folder again");
}

#[test]
fn refuses_an_archive_that_is_not_what_was_uploaded_before_opening_it() {
    let dir = TempDir::new("folder-changed");
    let archive = packed(&[("index.html", "home")]);
    for wrong in [
        FolderArchive { sha256: "0".repeat(64), ..described(&archive) },
        FolderArchive { bytes: described(&archive).bytes - 1, ..described(&archive) },
    ] {
        let (url, _) = serve_once(200, archive.clone());
        let wrong = FolderArchive { url: format!("{url}/upl_1"), ..wrong };
        let into = dir.path().join("checkout");
        let (fetched, _) = fetch(&client("http://127.0.0.1:9", dir.path()), &wrong, None, &into);
        let Err(SourceError::Failed(why)) = fetched else { panic!("{fetched:?}") };
        assert!(why.contains("is not what was uploaded"), "{why}");
        assert!(!into.join("index.html").exists());
    }
}

#[test]
fn takes_a_folder_without_the_projects_root_directory_as_that_directory() {
    let dir = TempDir::new("folder-root");
    let root = RootDirectory::parse("apps/web").unwrap();
    let inside = packed(&[("package.json", "{}"), ("index.html", "web")]);
    let (url, _) = serve_once(200, inside.clone());
    let upload = FolderArchive { url: format!("{url}/upl_1"), ..described(&inside) };
    let into = dir.path().join("checkout");
    let (fetched, said) = fetch(&client("http://127.0.0.1:9", dir.path()), &upload, root.as_ref(), &into);
    assert_eq!(fetched, Ok(String::new()));
    assert_eq!(read(into.join("apps/web/index.html")), "web");
    assert_eq!(
        said.get(1).map(String::as_str),
        Some("the folder holds no apps/web, so it is taken as the project's root directory, apps/web")
    );
    let whole = packed(&[("apps/web/index.html", "web"), ("package.json", "{}")]);
    let (url, _) = serve_once(200, whole.clone());
    let upload = FolderArchive { url: format!("{url}/upl_2"), ..described(&whole) };
    let into = dir.path().join("whole");
    let (_, said) = fetch(&client("http://127.0.0.1:9", dir.path()), &upload, root.as_ref(), &into);
    assert_eq!(
        (read(into.join("apps/web/index.html")), read(into.join("package.json"))),
        ("web".into(), "{}".into())
    );
    assert_eq!(said.len(), 1, "a folder that holds it is the repository: {said:?}");
}

/// The folder is not taken as that directory, which would build all of it.
#[test]
fn builds_no_folder_for_a_project_whose_root_directory_nobody_can_read() {
    let dir = TempDir::new("folder-unread-root");
    let archive = packed(&[("index.html", "the whole repository")]);
    let (url, _) = serve_once(200, archive.clone());
    let upload = FolderArchive { url: format!("{url}/upl_1"), ..described(&archive) };
    let (client, root) = (client("http://127.0.0.1:9", dir.path()), RootDirectory::unreadable(".. "));
    let source = FolderSource { client: &client, archive: &upload, root: Some(&root), say: &|_| {} };
    let into = dir.path().join("checkout");
    let request = BuildRequest {
        repo: &RepoRef::parse("acme/shop").unwrap(),
        branch: "main",
        commit: None,
        token: None,
        workdir: &into,
        root: Some(&root),
        timeout: Duration::from_secs(60),
        env: &std::collections::BTreeMap::new(),
        log: None,
        pushed: false,
        production: true,
        release: weft_application::ReleaseCommand::First,
        image: "localhost/weft-prj_shop",
        toolchain: None,
        settings: None,
        worker_only: false,
        deployment: weft_application::Deployment::default(),
    };
    let tools = BuildTools {
        source: &source,
        runner: &weft_adapter_fakes::ScriptedRunner::default(),
        release: &weft_adapter_fakes::ScriptedRunner::default(),
        open: &|dir: &Path| Box::new(weft_adapter_fs::FsRepo::within(&into, dir)),
        configs: &[],
        detector: &weft_adapter_frameworks::PackageJson,
        images: None,
        cache: None,
        toolchains: None,
        say: &|_| {},
        hooks: None,
        systems: None,
    };
    let built = run_build(&request, &tools);
    let why = built.result.expect_err("nothing is built of it");
    assert!(why.starts_with("the project's root directory (cannot be read: ..) "), "{why}");
    assert!(!into.exists(), "and nothing is fetched for it");
}

#[test]
fn refuses_a_folder_past_its_limits_before_writing_anything() {
    let dir = TempDir::new("folder-limits");
    let archive = dir.path().join("site.tar.gz");
    std::fs::write(&archive, packed(&[("a.txt", "12345"), ("b.txt", "67890"), ("c.txt", "x")])).unwrap();
    assert_eq!(within(&archive, 3, 11), Ok(3));
    for (entries, bytes) in [(2, 11), (3, 10)] {
        let refused = within(&archive, entries, bytes).unwrap_err();
        assert!(refused.contains("more than 1 GB or 100,000 files"), "{refused}");
    }
    std::fs::write(&archive, b"not an archive").unwrap();
    assert!(within(&archive, 3, 11).unwrap_err().starts_with("the folder's archive cannot be read"));
}

#[test]
fn keeps_no_setuid_bit_from_an_uploaded_folder() {
    let dir = TempDir::new("folder-modes");
    let folder = dir.path().join("site");
    std::fs::create_dir_all(&folder).unwrap();
    let tool = folder.join("tool");
    std::fs::write(&tool, "#!/bin/sh\n").unwrap();
    // Not by `write_program`: nothing runs this file, and its mode has to be 4755.
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o4755)).unwrap();
    let archive = dir.path().join("site.tar.gz");
    crate::archive::pack_folder(&folder, &archive).unwrap();
    let into = dir.path().join("checkout");
    crate::archive::unpack_upload(&archive, &into).unwrap();
    let mode = std::fs::metadata(into.join("tool")).unwrap().permissions().mode();
    assert_eq!(mode & 0o7777, 0o755, "executable still, setuid no more");
}

/// An archive of raw records: each its kind, how many bytes it says it holds, and that many `a`s.
fn records(archive: &Path, records: &[(tar::EntryType, u64)]) {
    let gzip =
        flate2::write::GzEncoder::new(std::fs::File::create(archive).unwrap(), flate2::Compression::fast());
    let mut tar = tar::Builder::new(gzip);
    for (kind, size) in records {
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(*kind);
        header.set_path("index.html").unwrap();
        header.set_size(*size);
        header.set_mode(0o644);
        header.set_cksum();
        tar.append(&header, std::io::repeat(b'a').take(*size)).unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap();
}

/// A file's name, where a link leads and what else is said of a file come before it, at any size the archive gives
/// them.
#[test]
fn refuses_a_name_that_unpacks_to_more_than_it_reads_of_one() {
    use tar::EntryType::{GNULongLink, GNULongName, Regular, XHeader};
    let dir = TempDir::new("folder-names");
    let archive = dir.path().join("site.tar.gz");
    for kind in [GNULongName, GNULongLink, XHeader] {
        records(&archive, &[(kind, 9 << 20), (Regular, 1)]);
        let refused = within_limits(&archive).unwrap_err();
        assert!(refused.contains("what it says of one file takes more than 8 MB"), "{kind:?}: {refused}");
    }
    let named = (GNULongName, 100 << 10);
    records(&archive, &[named, (Regular, 1), named, (Regular, 1), named, (Regular, 1)]);
    let refused = within(&archive, 10, 100).unwrap_err();
    assert!(refused.contains("more than 1 GB or 100,000 files"), "many names, each short enough: {refused}");
}

#[test]
fn takes_a_file_with_as_long_a_path_as_a_folder_may_hold() {
    let dir = TempDir::new("folder-long");
    let path = format!("{}/index.html", vec!["a-folder-of-some-length"; 125].join("/"));
    let archive = dir.path().join("site.tar.gz");
    std::fs::write(&archive, packed(&[(&path, "deep")])).unwrap();
    let into = dir.path().join("checkout");
    assert_eq!(unpack(&archive, &into), Ok(1));
    assert_eq!(read(into.join(path)), "deep");
}
