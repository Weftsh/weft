use serde_json::{Value, json};

use super::*;

/// What a control plane from before `also_on` writes of an app.
const BEFORE: &str = r#"{"project":"prj_web","name":"web","revision":"rev_1","environment":"production","server":"srv_a","host":"web.weft.test"}"#;

/// A router from before `also_on` reads past it, to the home alone: a name none of them knows is put in its place here.
/// An app on one server alone is written as it was before.
#[test]
fn an_app_that_calls_from_its_home_alone_is_the_one_of_before_and_one_that_spreads_is_read_past() {
    let before: InternalApp = serde_json::from_str(BEFORE).unwrap();
    assert!(before.also_on.is_empty());
    assert_eq!(serde_json::to_string(&before).unwrap(), BEFORE, "byte for byte");

    let spread = InternalApp { also_on: vec!["srv_b".to_owned()], ..before.clone() };
    let mut written = serde_json::to_value(&spread).unwrap();
    assert_eq!(serde_json::from_value::<InternalApp>(written.clone()).unwrap(), spread);
    let fields: &mut serde_json::Map<String, Value> = written.as_object_mut().unwrap();
    let also_on = fields.remove("also_on").unwrap();
    assert_eq!(also_on, json!(["srv_b"]));
    fields.insert("a_field_of_a_later_release".to_owned(), also_on);
    assert_eq!(serde_json::from_value::<InternalApp>(written).unwrap(), before);
}
