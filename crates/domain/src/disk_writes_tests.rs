use super::{DiskWrites, MOST_PLACES};

fn parts(path: &str) -> Vec<&str> {
    path.split('/').collect()
}

fn counted(files: &[(&str, u64)]) -> DiskWrites {
    let mut writes = DiskWrites::default();
    for (path, bytes) in files {
        writes.count(&parts(path), *bytes);
    }
    writes
}

#[test]
fn names_each_files_folder_to_two_levels_and_a_file_at_the_root_by_itself() {
    let writes = counted(&[("data/uploads/2026/a.png", 100), ("data/b.txt", 20), ("db.sqlite3", 4096)]);
    assert_eq!(writes.files, 3);
    assert_eq!(writes.bytes, 4216);
    assert_eq!(writes.places, ["data/", "data/uploads/", "db.sqlite3"]);
}

#[test]
fn names_a_place_once_however_many_files_are_in_it() {
    let writes = counted(&[("uploads/a.png", 1), ("uploads/b.png", 2), ("uploads/c.png", 3)]);
    assert_eq!((writes.files, writes.bytes), (3, 6));
    assert_eq!(writes.places, ["uploads/"]);
}

#[test]
fn names_the_same_few_places_whatever_order_the_files_are_found_in() {
    let names: Vec<String> = (0..9).map(|n| format!("p{n}/f")).collect();
    let forward: Vec<(&str, u64)> = names.iter().map(|n| (n.as_str(), 1)).collect();
    let backward: Vec<(&str, u64)> = forward.iter().rev().copied().collect();
    let (one, other) = (counted(&forward), counted(&backward));
    assert_eq!(one, other);
    assert_eq!(one.files, 9);
    assert_eq!(one.places.len(), MOST_PLACES);
    assert_eq!(one.places, ["p0/", "p1/", "p2/", "p3/", "p4/"]);
}

#[test]
fn does_not_look_in_caches_a_runtime_fills_again_at_any_depth() {
    for cache in [".next", "node_modules", "app/node_modules", "lib/__pycache__", "web/.next"] {
        assert!(!DiskWrites::looks_in(&parts(cache), false), "{cache}");
        assert!(!DiskWrites::looks_in(&parts(cache), true), "{cache} in an image");
    }
    for folder in ["data", "uploads", "next", "src/cache"] {
        assert!(DiskWrites::looks_in(&parts(folder), false), "{folder}");
    }
}

#[test]
fn does_not_look_in_the_folders_every_system_writes_in_an_images_root_alone() {
    for system in ["run", "tmp", "var/run", "var/log", "var/cache", "var/tmp"] {
        assert!(!DiskWrites::looks_in(&parts(system), true), "{system}");
        assert!(DiskWrites::looks_in(&parts(system), false), "{system} outside an image");
    }
    for kept in ["var", "var/lib", "var/lib/postgresql", "srv/run", "app/tmp"] {
        assert!(DiskWrites::looks_in(&parts(kept), true), "{kept}");
    }
}

#[test]
fn merges_two_servers_measures_of_one_app() {
    let one = counted(&[("uploads/a.png", 10), ("db.sqlite3", 100)]);
    let other = counted(&[("uploads/b.png", 5), ("cache.json", 1)]);
    let both = one.merged(other);
    assert_eq!((both.files, both.bytes), (4, 116));
    assert_eq!(both.places, ["cache.json", "db.sqlite3", "uploads/"]);
    assert!(!both.is_empty());
    assert!(DiskWrites::default().is_empty());
}

#[test]
fn leaves_out_the_places_it_names_none_of_on_the_wire() {
    let json = serde_json::to_value(DiskWrites::default()).unwrap();
    assert_eq!(json, serde_json::json!({"files": 0, "bytes": 0}));
    let back: DiskWrites = serde_json::from_value(serde_json::json!({"files": 1, "bytes": 2})).unwrap();
    assert!(back.places.is_empty());
}

/// The names are of files an app made on a server that is the customer's, and a person reads them in a terminal.
#[test]
fn holds_the_places_a_server_says_to_a_few_lines() {
    let said: Vec<String> = (0..40).rev().map(|n| format!("p{n:02}\u{1b}[2K{}", "x".repeat(9_000))).collect();
    let read: DiskWrites =
        serde_json::from_value(serde_json::json!({"files": 40, "bytes": 1, "places": said})).unwrap();
    assert_eq!(read.places.len(), MOST_PLACES);
    assert!(read.places[0].starts_with("p00 [2Kx") && read.places[0].len() == 512, "{:.40}", read.places[0]);
    let honest = counted(&[("data/caf\u{e9} menu/a.png", 1), ("db.sqlite3", 2)]);
    let back: DiskWrites = serde_json::from_value(serde_json::to_value(&honest).unwrap()).unwrap();
    assert_eq!(back, honest);
}
