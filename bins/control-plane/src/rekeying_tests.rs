use weft_application::rekey::Tally;
use weft_ports::SealedKind;

use super::{counted, said};
use crate::secret_keys::{BEFORE, LOST, NEXT, SecretKeys};

const OLD: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const NEW: &str = "2222222222222222222222222222222222222222222222222222222222222222";

fn keys(key: &str, beside: &[(&str, &str)]) -> SecretKeys {
    let found =
        |name: &str| beside.iter().find(|(set, _)| *set == name).map(|(_, value)| (*value).to_owned());
    SecretKeys::from_env(Some(key), found).unwrap().unwrap()
}

fn standing(variables: Tally, ssh_keys: Tally) -> Vec<(SealedKind, Tally)> {
    let none = Tally::default();
    vec![
        (SealedKind::Variables, variables),
        (SealedKind::SshKeys, ssh_keys),
        (SealedKind::CloudTokens, none),
        (SealedKind::BucketSecrets, none),
        (SealedKind::Answers, none),
    ]
}

fn unopenable(count: usize) -> Tally {
    Tally { unopenable: count, ..Tally::default() }
}

#[test]
fn says_counts_as_a_person_reads_them() {
    assert_eq!(counted(&[(SealedKind::Variables, 0)]), "no values");
    assert_eq!(counted(&[(SealedKind::Variables, 1), (SealedKind::SshKeys, 0)]), "1 variable");
    let three = [(SealedKind::Variables, 3), (SealedKind::SshKeys, 1), (SealedKind::Answers, 2)];
    assert_eq!(counted(&three), "3 variables, 1 SSH key and 2 kept answers");
}

#[test]
fn a_settled_control_plane_names_its_key() {
    let settled = keys(OLD, &[]);
    let id = settled.sealer.using().to_string();
    let said = said(&settled, &standing(Tally { kept: 4, ..Tally::default() }, Tally::default())).unwrap();
    assert_eq!(said, format!("values are sealed and keys signed under the secret key {id}"));
}

#[test]
fn an_accepting_control_plane_names_the_next_key() {
    let accepting = keys(OLD, &[(NEXT, NEW)]);
    let next = keys(NEW, &[]).sealer.using().to_string();
    let said =
        said(&accepting, &standing(Tally { leaving: 4, ..Tally::default() }, Tally::default())).unwrap();
    assert!(said.contains(&format!("WEFT_SECRET_KEY_NEXT's key {next} is accepted beside it")), "{said}");
}

#[test]
fn a_switched_control_plane_says_how_much_is_left_under_the_key_before() {
    let switched = keys(NEW, &[(BEFORE, OLD)]);
    let left = standing(Tally { leaving: 2, ..Tally::default() }, Tally { leaving: 1, ..Tally::default() });
    let said = said(&switched, &left).unwrap();
    assert!(said.ends_with("sealed again every 30 s (2 variables and 1 SSH key now)"), "{said}");
}

#[test]
fn refuses_to_start_holding_no_key_a_value_is_under() {
    let refused = said(&keys(NEW, &[]), &standing(unopenable(1), Tally::default())).unwrap_err();
    assert!(refused.starts_with("1 variable is sealed under no key this control plane holds"), "{refused}");
    assert!(refused.contains("in WEFT_SECRET_KEY_BEFORE"), "{refused}");
    assert!(refused.contains("WEFT_SECRET_KEY_LOST=1"), "{refused}");
    let refused = said(&keys(NEW, &[(BEFORE, OLD)]), &standing(unopenable(2), unopenable(1))).unwrap_err();
    assert!(refused.starts_with("2 variables and 1 SSH key are sealed under no key"), "{refused}");
    assert!(refused.contains("WEFT_SECRET_KEY_BEFORE is not the key they were sealed under"), "{refused}");
    let refused = said(&keys(OLD, &[(NEXT, NEW)]), &standing(unopenable(1), Tally::default())).unwrap_err();
    assert!(refused.contains("WEFT_SECRET_KEY is not the key they were sealed under"), "{refused}");
}

#[test]
fn starts_without_values_under_a_lost_key_when_the_operator_says() {
    let said = said(&keys(NEW, &[(LOST, "1")]), &standing(unopenable(3), Tally::default())).unwrap();
    assert!(said.ends_with("3 variables are under no key it holds, and stay as they are, unread, as WEFT_SECRET_KEY_LOST says"), "{said}");
}
