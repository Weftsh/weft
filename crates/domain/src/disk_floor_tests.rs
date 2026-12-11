use std::collections::BTreeMap;

use super::*;

const GB: u64 = 1 << 30;

fn disk(bytes_free: u64, files_free: u64) -> FreeDisk {
    FreeDisk { bytes_free, bytes_total: 100 * GB, files_free, files_total: 1_000_000 }
}

fn written(bytes: u64, files: u64) -> Written {
    Written { bytes, files }
}

#[test]
fn keeps_a_tenth_of_the_space_and_a_twentieth_of_the_inodes_unless_told() {
    let floor = DiskFloor::default();
    assert_eq!((floor.space_percent(), floor.files_percent()), (10, 5));
    assert_eq!(DiskFloor::parse("20").map(DiskFloor::files_percent), Ok(10));
    assert_eq!(DiskFloor::parse(" 15% ").map(DiskFloor::space_percent), Ok(15));
    assert_eq!(
        DiskFloor::parse("1").map(DiskFloor::files_percent),
        Ok(1),
        "never less than 1% of the inodes"
    );
    assert_eq!(DiskFloor::parse("3").map(DiskFloor::files_percent), Ok(1));
}

#[test]
fn refuses_a_floor_that_is_not_a_percent_from_one_to_fifty() {
    for text in ["0", "51", "100", "-5", "ten", "", "10GB", "10.5"] {
        let refused = DiskFloor::parse(text).unwrap_err();
        assert!(refused.to_string().contains(&format!("`{text}` is not")), "{refused}");
    }
}

#[test]
fn is_short_of_space_under_its_percent_and_never_at_it() {
    let floor = DiskFloor::DEFAULT;
    assert_eq!(floor.short(&disk(10 * GB, 500_000)), None, "exactly the floor is not under it");
    assert_eq!(floor.short(&disk(10 * GB - 1, 500_000)), Some(Short::Space));
    assert_eq!(floor.short(&disk(0, 0)), Some(Short::Space), "space first when both are short");
}

#[test]
fn is_short_of_inodes_under_half_the_floor() {
    let floor = DiskFloor::DEFAULT;
    assert_eq!(floor.short(&disk(50 * GB, 50_000)), None);
    assert_eq!(floor.short(&disk(50 * GB, 49_999)), Some(Short::Files));
}

#[test]
fn is_never_short_of_what_a_filesystem_does_not_count() {
    let btrfs = FreeDisk { bytes_free: 50 * GB, bytes_total: 100 * GB, files_free: 0, files_total: 0 };
    assert_eq!(DiskFloor::DEFAULT.short(&btrfs), None);
    let nothing = FreeDisk::default();
    assert_eq!(DiskFloor::DEFAULT.short(&nothing), None);
}

#[test]
fn reads_a_disk_of_exabytes_without_overflowing() {
    let huge = FreeDisk { bytes_free: u64::MAX / 20, bytes_total: u64::MAX, files_free: 1, files_total: 1 };
    assert_eq!(DiskFloor::DEFAULT.short(&huge), Some(Short::Space));
    assert!(DiskFloor::DEFAULT.refusal(&huge, Short::Space).contains("4% of its space is free"));
}

#[test]
fn says_how_full_the_disk_is_and_what_it_keeps() {
    let said = DiskFloor::DEFAULT.refusal(&disk(7 * GB, 500_000), Short::Space);
    assert_eq!(
        said,
        "this server's disk is nearly full: 7% of its space is free, and it keeps 10% free for the apps it runs \
         (decision 0185)"
    );
    let said = DiskFloor::DEFAULT.refusal(&disk(50 * GB, 30_000), Short::Files);
    assert!(said.contains("3% of its inodes is free, and it keeps 5% free"), "{said}");
}

#[test]
fn stops_the_app_that_grew_most_in_what_is_short() {
    let before =
        BTreeMap::from([("big", written(9 * GB, 10)), ("busy", written(GB, 10)), ("many", written(0, 0))]);
    let now = BTreeMap::from([
        ("big", written(9 * GB, 10)),
        ("busy", written(2 * GB, 11)),
        ("many", written(1000, 5000)),
    ]);
    assert_eq!(grew_most(&before, &now, Short::Space), Some(&"busy"), "not the largest: the one writing");
    assert_eq!(grew_most(&before, &now, Short::Files), Some(&"many"));
}

#[test]
fn stops_nothing_when_nothing_grew() {
    let before = BTreeMap::from([("a", written(GB, 10)), ("b", written(5 * GB, 2))]);
    let shrank = BTreeMap::from([("a", written(GB, 10)), ("b", written(GB, 1))]);
    assert_eq!(grew_most(&before, &shrank, Short::Space), None);
    assert_eq!(grew_most(&before, &shrank, Short::Files), None);
}

#[test]
fn judges_no_app_it_measured_only_once() {
    let before = BTreeMap::from([("old", written(GB, 1))]);
    let now = BTreeMap::from([("old", written(GB + 1, 1)), ("woken", written(50 * GB, 900))]);
    assert_eq!(
        grew_most(&before, &now, Short::Space),
        Some(&"old"),
        "the woken app wrote what it holds before"
    );
    assert_eq!(grew_most(&before, &now, Short::Files), None);
}

#[test]
fn breaks_a_tie_to_the_first() {
    let before = BTreeMap::from([("a", written(0, 0)), ("b", written(0, 0))]);
    let now = BTreeMap::from([("a", written(5, 1)), ("b", written(5, 1))]);
    assert_eq!(grew_most(&before, &now, Short::Space), Some(&"a"));
}

#[test]
fn counts_each_file_and_its_size() {
    let mut counted = Written::default();
    counted.count(10);
    counted.count(u64::MAX);
    assert_eq!(counted, written(u64::MAX, 2));
}
