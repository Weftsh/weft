//! Every operation that writes has its number in `WRITES`, or a reason to need none.

use weft_contracts::{Method, OPERATIONS, Operation};

use super::{NEED_NONE, WRITES};

/// What is wrong with where `operations` stand: one that writes is in `WRITES` or once in `NEED_NONE`, and nothing else
/// is there.
fn misplaced(operations: &[Operation]) -> Vec<String> {
    let excused = || NEED_NONE.iter().flat_map(|(_, ids)| *ids);
    let places = |op: &Operation| {
        let numbered = WRITES.iter().any(|(_, route, ..)| *route == (op.method, op.path));
        usize::from(numbered) + excused().filter(|id| **id == op.id).count()
    };
    let writes = || operations.iter().filter(|op| op.method != Method::Get);
    let wrong = writes()
        .filter(|op| places(op) != 1)
        .map(|op| format!("{} is to have a row in WRITES or a reason in NEED_NONE, and not both", op.id));
    let gone = excused().filter(|id| !writes().any(|op| op.id == **id));
    wrong
        .chain(gone.map(|id| format!("no operation that writes is {id}: take it out of NEED_NONE")))
        .collect()
}

#[test]
fn every_operation_that_writes_has_its_number_or_a_reason_to_need_none() {
    let wrong = misplaced(OPERATIONS);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn an_operation_with_neither_is_named_and_so_is_a_reason_for_one_that_is_gone() {
    let made_up = Operation { id: "weather.set", path: "/v1/weather", ..OPERATIONS[1] };
    let kept = OPERATIONS.iter().filter(|op| op.id != "env.set").copied();
    let wrong = misplaced(&kept.chain([Operation { method: Method::Put, ..made_up }]).collect::<Vec<_>>());
    assert_eq!(wrong.len(), 2, "{wrong:?}");
    assert!(wrong[0].starts_with("weather.set is to have a row in WRITES"), "{wrong:?}");
    assert!(wrong[1].starts_with("no operation that writes is env.set"), "{wrong:?}");
}
