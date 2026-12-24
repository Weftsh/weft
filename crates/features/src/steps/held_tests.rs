use super::Answered::{Changed, Failed, Given, Nothing};
use super::given_to_the_one_waiting;

#[test]
fn a_deploy_that_wakes_the_claim_is_given_to_it_however_long_the_server_took() {
    // It was taken before the step looked, or after; the routing table may move in between.
    assert_eq!(given_to_the_one_waiting(&[Changed, Given], &[]), Some(Ok(())));
    assert_eq!(given_to_the_one_waiting(&[Changed], &[Given]), Some(Ok(())));
    assert_eq!(given_to_the_one_waiting(&[], &[Changed, Given, Nothing]), Some(Ok(())));
    // A hold that ran out before the deploy was asked for says nothing of it.
    assert_eq!(given_to_the_one_waiting(&[Nothing], &[Given]), Some(Ok(())));
}

#[test]
fn a_claim_that_waits_out_its_hold_fails_though_the_next_one_is_given_the_deploy() {
    let given = given_to_the_one_waiting(&[], &[Nothing, Given]);
    assert!(given.unwrap().unwrap_err().contains("did not wake it"));
    let given = given_to_the_one_waiting(&[Changed], &[Failed("503: busy".to_owned()), Given]);
    assert!(given.unwrap().unwrap_err().contains("503: busy"));
}

#[test]
fn a_claim_not_answered_yet_is_waited_for() {
    assert_eq!(given_to_the_one_waiting(&[Nothing], &[]), None);
    assert_eq!(given_to_the_one_waiting(&[], &[Changed]), None);
}
