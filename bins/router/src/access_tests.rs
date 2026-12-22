use super::*;

const MINUTE: u64 = 1_796_400_000_000;

fn shop(host: &str) -> At<'_> {
    At { project: "prj_shop", revision: "rev_1", host }
}

fn texts(closed: &[(u64, Vec<AgentLogLine>)]) -> Vec<String> {
    closed.iter().flat_map(|(_, lines)| lines.iter().map(|l| l.text.clone())).collect()
}

#[test]
fn counts_a_pages_requests_as_one_line_for_each_person_and_address() {
    let log = AccessLog::default();
    let (home, office) = (Some("203.0.113.9".parse().unwrap()), Some("198.51.100.4".parse().unwrap()));
    for _ in 0..30 {
        log.saw(MINUTE + 1_000, shop("x--shop.preview.test"), &Seen::Person("octocat".into()), home);
    }
    log.saw(MINUTE + 2_000, shop("x--shop.preview.test"), &Seen::Person("octocat".into()), office);
    log.saw(MINUTE + 3_000, shop("x--shop.preview.test"), &Seen::Refused("monalisa".into()), home);
    log.saw(MINUTE + 4_000, shop("x--shop.preview.test"), &Seen::NoCredential, None);
    let closed = log.closed(MINUTE + 60_000);
    assert_eq!(closed.len(), 1);
    let (minute, lines) = &closed[0];
    assert_eq!(*minute, MINUTE);
    assert!(lines.iter().all(|l| l.process == "access" && l.project == "prj_shop" && l.revision == "rev_1"));
    assert!(lines.iter().all(|l| l.at == MINUTE));
    let mut said = texts(&closed);
    said.sort();
    assert_eq!(
        said,
        [
            "allowed octocat (GitHub) from 198.51.100.4 at x--shop.preview.test: 1 request",
            "allowed octocat (GitHub) from 203.0.113.9 at x--shop.preview.test: 30 requests",
            "refused a request with no session or token from an unknown address at x--shop.preview.test: 1 request",
            "refused monalisa (GitHub) from 203.0.113.9 at x--shop.preview.test: 1 request",
        ]
    );
}

#[test]
fn keeps_the_minute_in_progress_until_it_ends() {
    let log = AccessLog::default();
    log.saw(MINUTE + 59_999, shop("a.test"), &Seen::BypassToken, None);
    log.saw(MINUTE + 60_000, shop("a.test"), &Seen::ShareLink(None), None);
    let first = log.closed(MINUTE + 61_000);
    assert_eq!(texts(&first), ["allowed a bypass token from an unknown address at a.test: 1 request"]);
    assert!(log.closed(MINUTE + 119_999).is_empty(), "the next minute has not ended");
    let second = log.closed(MINUTE + 120_000);
    assert_eq!(second[0].0, MINUTE + 60_000);
    assert_eq!(texts(&second), ["allowed a share link from an unknown address at a.test: 1 request"]);
    assert!(log.closed(MINUTE + 999_000).is_empty(), "a minute is written once");
}

#[test]
fn names_the_share_link_each_visitor_came_in_by_so_the_one_to_revoke_is_known() {
    let log = AccessLog::default();
    let address = Some("203.0.113.9".parse().unwrap());
    for id in ["shl_one", "shl_two", "shl_two"] {
        log.saw(MINUTE + 1_000, shop("x--shop.preview.test"), &Seen::ShareLink(Some(id.to_owned())), address);
    }
    let mut said = texts(&log.closed(MINUTE + 60_000));
    said.sort();
    assert_eq!(
        said,
        [
            "allowed share link shl_one from 203.0.113.9 at x--shop.preview.test: 1 request",
            "allowed share link shl_two from 203.0.113.9 at x--shop.preview.test: 2 requests",
        ]
    );
}

#[test]
fn itemises_at_most_two_hundred_lines_a_minute_for_each_project_and_counts_the_rest() {
    let log = AccessLog::default();
    for i in 0..250u32 {
        let address = Some(IpAddr::from([198, 51, 100, u8::try_from(i % 250).unwrap()]));
        log.saw(MINUTE, shop("a.test"), &Seen::SentToSignIn, address);
        if i < 60 {
            log.saw(MINUTE, shop("a.test"), &Seen::SentToSignIn, address);
        }
    }
    let other = At { project: "prj_blog", revision: "rev_9", host: "b.test" };
    log.saw(MINUTE, other, &Seen::BypassToken, None);
    let closed = log.closed(MINUTE + 60_000);
    let lines = &closed[0].1;
    let shop: Vec<_> = lines.iter().filter(|l| l.project == "prj_shop").collect();
    assert_eq!(shop.len(), LINES_A_MINUTE + 1);
    assert_eq!(
        shop.last().unwrap().text,
        "50 requests not itemised this minute: a router writes 200 access lines a minute for each project"
    );
    let counted: u64 = shop
        .iter()
        .take(LINES_A_MINUTE)
        .map(|l| l.text.rsplit(": ").next().unwrap().split(' ').next().unwrap().parse::<u64>().unwrap())
        .sum();
    assert_eq!(counted, 260, "a line already itemised goes on counting");
    assert_eq!(
        lines.iter().filter(|l| l.project == "prj_blog").count(),
        1,
        "another project has its own room"
    );
}

#[test]
fn writes_each_minute_beside_the_agent_joining_one_already_there() {
    let dir = weft_testkit::TempDir::new("router-access");
    let log = AccessLog::default();
    log.saw(MINUTE, shop("a.test"), &Seen::BadShareLink, None);
    let (minute, lines) = log.closed(MINUTE + 60_000).remove(0);
    write(dir.path(), minute, &lines).unwrap();
    write(dir.path(), minute, &lines).unwrap();
    let names: Vec<String> = std::fs::read_dir(dir.path().join(ACCESS_DIR))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(names, [format!("{MINUTE}.json")], "nothing is left beside it");
    let kept: Vec<AgentLogLine> =
        serde_json::from_slice(&std::fs::read(dir.path().join(ACCESS_DIR).join(&names[0])).unwrap()).unwrap();
    assert_eq!(kept.len(), 2);
}

#[test]
fn stops_writing_once_a_day_of_minutes_waits_for_the_agent() {
    let dir = weft_testkit::TempDir::new("router-access-full");
    let folder = dir.path().join(ACCESS_DIR);
    std::fs::create_dir_all(&folder).unwrap();
    for minute in 0..KEPT_MINUTES {
        std::fs::write(folder.join(format!("{minute}.json")), "[]").unwrap();
    }
    let error = write(dir.path(), MINUTE, &[]).unwrap_err();
    assert!(error.to_string().contains("a day of access lines the agent has not taken"), "{error}");
    assert!(!folder.join(format!("{MINUTE}.json")).exists());
    std::fs::remove_file(folder.join("0.json")).unwrap();
    write(dir.path(), MINUTE, &[]).unwrap();
}

/// The lines beside the agent, by the minute each is in.
fn beside_the_agent(dir: &Path) -> Vec<(u64, usize)> {
    let Ok(entries) = std::fs::read_dir(dir.join(ACCESS_DIR)) else { return Vec::new() };
    let mut minutes: Vec<(u64, usize)> = entries
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file())
        .map(|path| {
            let lines: Vec<AgentLogLine> = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            let start: u64 = path.file_stem().unwrap().to_str().unwrap().parse().unwrap();
            ((start - MINUTE) / MINUTE_MS, lines.len())
        })
        .collect();
    minutes.sort_unstable();
    minutes
}

/// Every minute that had ended was taken out of memory before the first was written: one that could not be lost who
/// opened every project's previews in it, and in the minutes after it.
#[test]
fn a_minute_that_cannot_be_written_is_written_later_and_keeps_no_other_from_the_agent() {
    let dir = weft_testkit::TempDir::new("router-access-unwritten");
    let log = AccessLog::default();
    log.saw(MINUTE, shop("a.test"), &Seen::BypassToken, None);
    log.saw(MINUTE + MINUTE_MS, shop("a.test"), &Seen::BypassToken, None);
    let in_the_way = dir.path().join(ACCESS_DIR).join(format!("{MINUTE}.json"));
    std::fs::create_dir_all(&in_the_way).unwrap();
    log.write_closed(dir.path(), MINUTE + 2 * MINUTE_MS).unwrap_err();
    assert_eq!(beside_the_agent(dir.path()), [(1, 1)]);

    std::fs::remove_dir(&in_the_way).unwrap();
    log.write_closed(dir.path(), MINUTE + 3 * MINUTE_MS).unwrap();
    log.write_closed(dir.path(), MINUTE + 4 * MINUTE_MS).unwrap();
    assert_eq!(beside_the_agent(dir.path()), [(0, 1), (1, 1)], "each once");
}

#[test]
fn lets_go_of_what_the_agents_folder_has_no_room_for_and_of_the_oldest_a_disk_never_takes() {
    let dir = weft_testkit::TempDir::new("router-access-let-go");
    let folder = dir.path().join(ACCESS_DIR);
    let log = AccessLog::default();
    std::fs::write(&folder, "in the way").unwrap();
    for minute in 0..20 {
        log.saw(MINUTE + minute * MINUTE_MS, shop("a.test"), &Seen::BypassToken, None);
        let written = log.write_closed(dir.path(), MINUTE + minute * MINUTE_MS);
        assert_eq!(written.is_err(), minute >= 1);
    }
    assert_eq!(log.unwritten.lock().unwrap().minutes.len(), 14, "a quarter of an hour of them");

    std::fs::remove_file(&folder).unwrap();
    std::fs::create_dir(&folder).unwrap();
    for waiting in 0..KEPT_MINUTES {
        std::fs::write(folder.join(format!("{waiting}.json")), "[]").unwrap();
    }
    let full = log.write_closed(dir.path(), MINUTE + 20 * MINUTE_MS).unwrap_err();
    assert!(full.to_string().contains("a day of access lines the agent has not taken"), "{full}");
    assert!(log.unwritten.lock().unwrap().minutes.is_empty(), "left out on purpose: not tried again");
}
