use super::*;
use crate::OPERATIONS;

#[test]
fn every_operation_says_what_it_answers_in_the_contracts_order() {
    let operations: Vec<&str> = OPERATIONS.iter().map(|op| op.id).collect();
    let answers: Vec<&str> = ANSWERS.iter().map(|answer| answer.id).collect();
    assert_eq!(answers, operations, "one line in ANSWERS per operation, in OPERATIONS' order");
}

#[test]
fn every_answer_succeeds_with_a_status_in_the_2xx_range() {
    for answer in ANSWERS {
        assert!(!answer.statuses.is_empty(), "{} says no status", answer.id);
        for status in answer.statuses {
            assert!((200..300).contains(status), "{} answers {status}", answer.id);
        }
    }
}

#[test]
fn a_body_keeps_every_schema_it_refers_to() {
    for answer in ANSWERS {
        let mut schemas = Schemas::new();
        let body = answer.body.schema(&mut schemas);
        let reference = body.get("$ref").or_else(|| body["items"].get("$ref")).and_then(Value::as_str);
        let name = reference.and_then(|r| r.strip_prefix("#/components/schemas/"));
        assert!(name.is_some_and(|name| schemas.contains_key(name)), "{}: {body}", answer.id);
    }
}
