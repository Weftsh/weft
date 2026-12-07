//! Every target over its seeds, and every input a fuzzer found worth keeping: what was once found stays fixed. And
//! the list of targets, the seeds, cargo-fuzz's shell and the heavy workflow name the same targets, so none is left
//! out of a run.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};

fn here() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{dir:?}: {e}"))
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn targets() -> Vec<String> {
    let mut names: Vec<String> = weft_fuzz::TARGETS.iter().map(|(name, _)| (*name).to_owned()).collect();
    names.sort();
    names
}

#[test]
fn every_target_keeps_its_promises_over_its_seeds() {
    for (name, target) in weft_fuzz::TARGETS {
        let dir = here().join("seeds").join(name);
        let seeds: Vec<PathBuf> = names_in(&dir).into_iter().map(|seed| dir.join(seed)).collect();
        assert!(!seeds.is_empty(), "{name} has no seeds");
        for seed in seeds {
            eprintln!("{name}: {}", seed.display());
            target(&std::fs::read(&seed).unwrap());
        }
    }
}

#[test]
fn every_target_has_seeds_and_a_fuzzer_and_nothing_else_does() {
    assert_eq!(names_in(&here().join("seeds")), targets(), "seeds/ holds a folder per target");
    let shell = here().join("../../fuzz/fuzz_targets");
    let fuzzers: Vec<String> =
        names_in(&shell).into_iter().map(|file| file.trim_end_matches(".rs").to_owned()).collect();
    assert_eq!(fuzzers, targets(), "fuzz/fuzz_targets holds a fuzzer per target");
    let manifest = std::fs::read_to_string(here().join("../../fuzz/Cargo.toml")).unwrap();
    for name in targets() {
        assert!(manifest.contains(&format!("name = \"{name}\"")), "fuzz/Cargo.toml builds {name}");
    }
    let heavy = std::fs::read_to_string(here().join("../../.github/workflows/heavy.yml")).unwrap();
    let matrix = heavy.lines().find_map(|line| line.trim().strip_prefix("target: [")).unwrap_or_default();
    let mut listed: Vec<String> =
        matrix.trim_end_matches(']').split(',').map(|name| name.trim().to_owned()).collect();
    listed.sort();
    assert_eq!(listed, targets(), "the heavy workflow fuzzes every target");
}
