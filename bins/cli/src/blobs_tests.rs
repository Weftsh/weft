use std::io::Write;

use weft_testkit::TempDir;

use super::*;

/// A bucket that answers one request with `answer` and hangs up: the URL it signed for `a.bin`.
fn answers(answer: &'static str) -> SignedBlob {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/a.bin?X-Amz-Signature=abc", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
        let mut asked = String::new();
        while std::io::BufRead::read_line(&mut reader, &mut asked).unwrap() > 2 {}
        stream.write_all(answer.as_bytes()).unwrap();
    });
    SignedBlob {
        project: "shop".to_owned(),
        path: "a.bin".to_owned(),
        method: "GET".to_owned(),
        url,
        expires_at: 0,
    }
}

/// Fetches it into a folder of its own, and says what was then in that folder.
fn got(answer: &'static str, most: u64) -> (Result<Moved, ApiError>, Vec<String>) {
    let dir = TempDir::new("blobs-get");
    let got = get(&Trust::default(), "shop", &answers(answer), &dir.path().join("a.bin"), most);
    let left = std::fs::read_dir(dir.path()).unwrap();
    (got, left.map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect())
}

#[test]
fn a_file_has_the_time_its_size_takes_over_a_slow_link() {
    const MB: u64 = 1024 * 1024;
    assert_eq!(time_for(0), ANSWERS_WITHIN);
    assert_eq!(time_for(4096), ANSWERS_WITHIN, "a small one has the time a bucket has to answer");
    assert_eq!(time_for(32 * MB), ANSWERS_WITHIN + Duration::from_secs(1024));
    assert_eq!(time_for(LARGEST), ANSWERS_WITHIN + Duration::from_secs(163_840), "45 hours and a half");
}

/// Sparse files: neither takes any room.
#[test]
fn a_file_is_sent_up_to_the_most_a_bucket_takes_and_not_a_byte_over() {
    let dir = TempDir::new("blobs-put");
    let path = dir.path().join("backup.tar");
    File::create(&path).unwrap().set_len(LARGEST).unwrap();
    assert_eq!(to_send(&path).unwrap().1, LARGEST);
    File::create(&path).unwrap().set_len(LARGEST + 1).unwrap();
    let refused = to_send(&path).unwrap_err();
    assert_eq!(refused.code, ErrorCode::InvalidInput);
    let said = "backup.tar is 5.1 GiB, larger than the 5 GiB that `weft blobs` moves in one piece";
    assert!(refused.message.ends_with(said), "{}", refused.message);
}

#[test]
fn a_download_that_says_it_is_too_large_is_refused_before_any_of_it_is_written() {
    let (refused, left) =
        got("HTTP/1.1 200 OK\r\ncontent-length: 5368709121\r\n\r\nthe first of it", LARGEST);
    let refused = refused.unwrap_err();
    assert_eq!(refused.code, ErrorCode::InvalidInput);
    assert_eq!(
        refused.message,
        "a.bin is 5.1 GiB, larger than the 5 GiB that `weft blobs` moves in one piece: fetch it with the URL that \
         `weft blobs url` prints"
    );
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn a_download_that_does_not_say_its_size_stops_at_the_most_and_says_so() {
    const UNSAID: &str = "HTTP/1.1 200 OK\r\nconnection: close\r\n\r\neleven byte";
    let (refused, left) = got(UNSAID, 10);
    let refused = refused.unwrap_err();
    assert_eq!(refused.code, ErrorCode::InvalidInput);
    assert!(refused.message.starts_with("a.bin is larger than the 10 bytes that"), "{}", refused.message);
    assert!(left.is_empty(), "{left:?}");
    let (whole, left) = got(UNSAID, 11);
    assert_eq!((whole.unwrap().size, left), (11, vec!["a.bin".to_owned()]));
}

#[test]
fn a_download_cut_off_half_way_is_a_failure_and_leaves_nothing() {
    let (cut, left) = got("HTTP/1.1 200 OK\r\ncontent-length: 20\r\n\r\nhalf of it", LARGEST);
    assert_eq!(cut.unwrap_err().code, ErrorCode::Internal);
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn names_the_bucket_and_never_the_signature_when_it_cannot_be_reached() {
    let url = "https://acme.s3.example/blobs/prj_1/a.png?X-Amz-Signature=abc";
    assert_eq!(origin(url), "https://acme.s3.example");
    let said = unreachable(url, &"connection refused").message;
    assert!(!said.contains("Signature") && said.contains("acme.s3.example"), "{said}");
}

#[test]
fn says_s3s_reason_for_a_refusal() {
    let body = "<Error><Code>AccessDenied</Code><Message>Request has expired</Message></Error>";
    assert_eq!(refused(403, body), "403, AccessDenied");
    assert_eq!(refused(500, "oops"), "500");
}
