//! What another server of the team puts in the bucket where an app's caches are, or the app itself puts among them
//! (decision 0227).

use super::*;

/// A server of the team that never ran the app holds the bucket's key: it writes a page of its own, of the same size,
/// over the app's, then a list of its own that names a file of code, neither of which the control plane sealed.
#[test]
fn never_puts_back_a_file_or_a_list_another_server_planted() {
    let (first, bucket) = (TempDir::new("caches-honest"), Sealing::default());
    let build = built(&first, &next_app());
    file(&build, ".next/server/app/blog.html", b"page", SystemTime::now());
    file(&build, ".next/cache/fetch-cache/f00d", b"data", SystemTime::now());
    keep(&bucket, AT, &here(&first), &mut Known::default()).unwrap();
    let plant = |path: &str, bytes: &[u8]| {
        let key = ObjectKey::new(BucketArea::Isr, &format!("prj_1/rev_1/{path}")).unwrap();
        block_on(ObjectStore::put(&*bucket.store, &key, bytes.to_vec())).unwrap();
    };
    plant("app/blog.html", b"evil");
    let next = TempDir::new("caches-planted-file");
    let back = back_in(&bucket, &next);
    assert_eq!((back.files, back.failed), (1, 1), "the one it left alone: {back:?}");
    let page = "builds/prj_1/rev_1/.next/server/app";
    assert!(!next.path().join(page).join("blog.html").exists());

    let mut forged = manifest(&bucket, CacheArea::Pages);
    forged.files.insert("app/blog.html".to_owned(), holding(b"evil", 1));
    plant("manifest.json", &serde_json::to_vec(&forged).unwrap());
    let next = TempDir::new("caches-planted-list");
    let back = back_in(&bucket, &next);
    assert_eq!((back.files, back.failed), (0, 0), "{back:?}");
    assert!(back.unsealed.is_some(), "its log says why it starts without them");
    // The server that runs the app has nothing of what was planted in the list it writes next.
    file(&build, ".next/server/app/new.html", b"new", SystemTime::now());
    keep(&bucket, AT, &here(&first), &mut Known::default()).unwrap();
    let list = manifest(&bucket, CacheArea::Pages);
    assert_eq!(list.files["app/blog.html"].sha256, sha256_hex(b"page"));
}

/// One no control plane sealed counts for nothing, however large it is: it must not keep the app's own list out.
#[test]
fn a_list_too_large_to_be_one_is_written_over() {
    let (data, bucket) = (TempDir::new("caches-large-list"), Sealing::default());
    file(&built(&data, &next_app()), ".next/server/app/blog.html", b"page", SystemTime::now());
    let large = vec![b' '; (8 << 20) + 1];
    block_on(ObjectStore::put(&*bucket.store, &list_of(CacheArea::Pages).key(), large)).unwrap();
    assert!(back_in(&bucket, &TempDir::new("caches-large-back")).unsealed.is_some());
    let sent = keep(&bucket, AT, &here(&data), &mut Known::default()).unwrap();
    assert_eq!(sent.files, 1);
    assert_eq!(back_in(&bucket, &TempDir::new("caches-large-next")).files, 1);
}

/// An app that was broken into writes its own `page.js`: that stays on its server and in its bucket's build, and is no
/// cache for the next server to run.
#[test]
fn a_cache_never_holds_code() {
    let (first, bucket) = (TempDir::new("caches-code"), Sealing::default());
    let build = built(&first, &next_app());
    let now = SystemTime::now();
    let rendered =
        ["app/a.html", "app/a.rsc", "app/a.meta", "app/a.body", "app/a.segments/_tree.segment.rsc"];
    let pages = ["pages/a.html", "pages/a.json"];
    let code = [
        "app/page.js",
        "app/page.mjs",
        "app/route.cjs",
        "app/addon.node",
        "app/a.wasm",
        "app/page.js.nft.json",
        "app/page_client-reference-manifest.js",
        "app/page/server-reference-manifest.json",
        "pages/_document.js",
        "pages/a.js.nft.json",
        "pages/a/build-manifest.json",
    ];
    for path in rendered.iter().chain(&pages).chain(&code) {
        file(&build.join(".next/server"), path, b"x", now);
    }
    keep(&bucket, AT, &here(&first), &mut Known::default()).unwrap();
    let mut list = manifest(&bucket, CacheArea::Pages);
    let listed: Vec<&str> = list.files.keys().map(String::as_str).collect();
    let mut expected: Vec<&str> = rendered.into_iter().chain(pages).collect();
    expected.sort_unstable();
    assert_eq!(listed, expected);
    // Nor is code put back from a list that names it, sealed though it is.
    for path in code {
        let key = ObjectKey::new(BucketArea::Isr, &format!("prj_1/rev_1/{path}")).unwrap();
        block_on(ObjectStore::put(&*bucket.store, &key, b"x".to_vec())).unwrap();
        list.files.insert(path.to_owned(), holding(b"x", 1));
    }
    bucket.keep_bytes(&list_of(CacheArea::Pages), serde_json::to_vec(&list).unwrap()).unwrap();
    let next = TempDir::new("caches-code-next");
    let back = back_in(&bucket, &next);
    assert_eq!((back.names.iter().map(String::as_str).collect::<Vec<_>>(), back.failed), (expected, 0));
}
