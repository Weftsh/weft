//! Which deployment is said to go with its deleted branch, and when (decision 0258).

use super::*;

const LOGIN: &str = "feature/login";

fn id(name: &str) -> RevisionId {
    RevisionId::parse(name).unwrap()
}

fn made(name: &str, branch: &str) -> Revision {
    Revision {
        id: id(name),
        project: ProjectId::parse("prj_1").unwrap(),
        branch: branch.to_owned(),
        environment: EnvTarget::Preview,
        promoted_from: None,
        stops: 0,
        commit: None,
        commit_message: None,
        status: RevisionStatus::Ready,
        failure: None,
        warnings: Vec::new(),
        running: None,
        smoke: None,
        github: None,
        created_at: Timestamp::from_millis(0),
        removed: None,
    }
}

/// Which of `revisions`, newest first, go with [`LOGIN`], whose removal takes those up to `newest`.
fn goes(newest: &str, revisions: &[Revision], live: Option<&str>) -> Vec<String> {
    let due = Timestamp::from_millis(7);
    let waiting = BTreeMap::from([(LOGIN.to_owned(), WaitingRemoval { newest: id(newest), due })]);
    let going = going(&waiting, revisions, live.map(id).as_ref(), "main");
    assert!(going.values().all(|at| *at == due));
    going.into_keys().map(|id| id.to_string()).collect()
}

#[test]
fn the_newest_ready_one_of_the_branch_goes_past_a_build_that_failed() {
    let failed = Revision { status: RevisionStatus::Failed, ..made("rev_3", LOGIN) };
    let all = [failed, made("rev_2", LOGIN), made("rev_1", LOGIN), made("rev_0", "main")];
    assert_eq!(goes("rev_3", &all, None), ["rev_2"]);
    assert_eq!(goes("rev_2", &all, None), ["rev_2"]);
    let none = going(&BTreeMap::new(), &all, None, "main");
    assert!(none.is_empty(), "nothing waits");
}

#[test]
fn one_made_after_the_branch_was_deleted_stays_and_until_it_is_ready_the_one_before_goes() {
    let mut all = [made("rev_2", LOGIN), made("rev_1", LOGIN)];
    assert_eq!(goes("rev_1", &all, None), [""; 0]);
    all[0].status = RevisionStatus::Building;
    assert_eq!(goes("rev_1", &all, None), ["rev_1"]);
}

#[test]
fn nothing_goes_where_another_branch_has_the_address() {
    let (other, login) = (made("rev_2", "feature-login"), made("rev_1", LOGIN));
    assert_eq!(BranchLabel::from_branch(&other.branch), BranchLabel::from_branch(LOGIN));
    assert_eq!(goes("rev_1", &[other.clone(), login.clone()], None), [""; 0]);
    let (other, login) = (Revision { id: id("rev_1"), ..other }, Revision { id: id("rev_2"), ..login });
    assert_eq!(goes("rev_2", &[login, other], None), ["rev_2"], "it has the newer one there");
}

#[test]
fn what_production_serves_does_not_go_nor_one_older_that_nothing_serves() {
    let all = [made("rev_2", LOGIN), made("rev_1", LOGIN)];
    assert_eq!(goes("rev_2", &all, Some("rev_2")), [""; 0]);
    assert_eq!(goes("rev_2", &all, Some("rev_1")), ["rev_2"]);
}

#[test]
fn nothing_goes_of_a_branch_that_became_the_production_branch() {
    let waits = WaitingRemoval { newest: id("rev_1"), due: Timestamp::from_millis(7) };
    let waiting = BTreeMap::from([(LOGIN.to_owned(), waits)]);
    assert!(going(&waiting, &[made("rev_1", LOGIN)], None, LOGIN).is_empty());
}

#[test]
fn neither_one_removed_already_nor_productions_build_of_the_preview_goes() {
    let removed = Some(Removed { at: Timestamp::from_millis(1), by: "ada".to_owned() });
    let gone = Revision { removed, ..made("rev_1", LOGIN) };
    let productions = Revision { promoted_from: Some(id("rev_1")), ..made("rev_2", LOGIN) };
    assert_eq!(goes("rev_2", &[productions, gone], None), [""; 0]);
}
