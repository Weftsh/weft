use super::*;

/// The processor time this thread has had, in hundredths of a second. Unlike a clock it stands still while others run.
fn worked() -> u64 {
    let stat = std::fs::read_to_string("/proc/thread-self/stat").expect("Linux says what a thread has had");
    // The thread's name comes first, in brackets, and may hold a space. `utime` and `stime` are the 12th and 13th after it.
    let (_, after) = stat.rsplit_once(") ").expect("a name in brackets");
    after.split(' ').skip(11).take(2).map(|ticks| ticks.parse::<u64>().expect("a number")).sum()
}

/// The work for eight lines and for one as long as all of them, when the one is slow: as much when the work grows with the
/// length, eight times as much when with its square. What else runs on the machine under a virtual one can make either side
/// cost more for a moment, never less, so it is the least of three looks that counts. A second of work outlasts that.
fn slow(mut look: impl FnMut() -> (u64, u64)) -> Option<(u64, u64)> {
    let (mut eight, mut one) = look();
    for _ in 0..2 {
        if one <= 3 * eight || eight >= 100 {
            break;
        }
        let again = look();
        (eight, one) = (eight.min(again.0), one.min(again.1));
    }
    (one > 3 * eight).then_some((eight, one))
}

#[test]
fn a_long_line_is_cleaned_in_time_that_grows_with_its_length() {
    // Each mark a rule looks for and each word it reads, over and over. A rule that reads on to the end of the line, or to
    // the next space, before it knows that it has to does many times the work over some of them.
    let pieces = [
        "\"a\" ",
        "a=a&",
        "'",
        "`",
        "\"",
        "\\\"",
        "bearer ",
        "bearer/",
        "aaaaaa:",
        "weft_a=",
        "team_a ",
        "team_",
        "a@",
        "a%40",
        "1.",
        "a:",
        "://",
        "%22",
        "%22a%22 ",
        "a%27 ",
        "%20",
        "bearer%20",
        "%5Bearer%20",
        "%2eyJ",
        "%3D",
        "weft_a%3D",
        "aaaaaa%3A",
        "00112233445566778899aabbccddeeff'",
    ];
    // The same text as eight lines and as one, again and again until the eight took ten hundredths: `worked` cuts off up
    // to two, which on a fast machine is all that one time takes.
    let look = |piece: &str| {
        let [short, long] = [8_000, 64_000].map(|bytes| piece.repeat(bytes / piece.len()));
        let (start, mut rounds) = (worked(), 0);
        while worked() - start < 10 {
            (0..8).for_each(|_| drop(message(&short)));
            rounds += 1;
        }
        let eight = worked() - start;
        (0..rounds).for_each(|_| drop(message(&long)));
        (eight, worked() - start - eight)
    };
    // Side by side, so that a rule that is slow on many of them fails soon.
    let slow: Vec<_> = std::thread::scope(|scope| {
        let each = pieces.map(|piece| scope.spawn(move || (piece, slow(|| look(piece)))));
        let looked = each.into_iter().map(|cleaned| cleaned.join().expect("cleaned"));
        looked.filter_map(|(piece, work)| Some((piece, work?))).collect()
    });
    assert!(slow.is_empty(), "the work for eight lines, and for one as long as all of them: {slow:?}");
}

#[test]
fn a_line_is_slow_when_no_look_says_otherwise() {
    let of = |looks: &[(u64, u64)]| {
        let mut looks = looks.iter().copied();
        slow(|| looks.next().expect("no more looks than it takes"))
    };
    // Measured beside the crate's other tests, with nothing slow in the code: a burst in the one line, then none.
    assert_eq!(of(&[(12, 40), (12, 12)]), None);
    assert_eq!(of(&[(12, 12)]), None);
    // A rule that looks for `://` in the whole line again for each word of it.
    assert_eq!(of(&[(12, 79), (30, 81), (13, 78)]), Some((12, 78)));
    assert_eq!(of(&[(714, 7058)]), Some((714, 7058)));
}
