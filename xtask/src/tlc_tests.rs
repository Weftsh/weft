use super::*;

#[test]
fn more_models_get_more_runners() {
    let parts = |configs| parts_for(configs).unwrap();
    assert_eq!([0, 1, 150, 151, 684, 751].map(parts), [1, 1, 1, 2, 5, 6]);
}
