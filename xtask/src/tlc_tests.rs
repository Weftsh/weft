use std::path::PathBuf;

use super::*;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

/// Each runner is told the models it checks by name, and `tools/check-specs.sh` adds their must-fail configs.
#[test]
fn every_model_is_checked_on_one_runner_and_on_no_other() {
    let mut told: Vec<String> = Vec::new();
    for part in Part::all(parts(&root()).unwrap()) {
        told.extend(every_model(&root(), part).unwrap());
    }
    told.sort();
    let mut models: Vec<String> = std::fs::read_dir(root().join(SPECS))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter_map(|name| name.strip_suffix("MC.cfg").map(|model| format!("{model}MC")))
        .collect();
    models.sort();
    assert_eq!(told, models);
}

#[test]
fn more_models_get_more_runners() {
    let parts = |configs| parts_for(configs).unwrap();
    assert_eq!([0, 1, 200, 201, 684, 801].map(parts), [1, 1, 1, 2, 4, 5]);
}
