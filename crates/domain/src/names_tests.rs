use proptest::prelude::*;

use super::*;

#[test]
fn accepts_an_ordinary_project_name() {
    assert_eq!(ProjectSlug::parse("my-app-2").map(|s| s.to_string()), Ok("my-app-2".to_owned()));
}

#[test]
fn refuses_project_names_that_would_break_urls() {
    assert_eq!(ProjectSlug::parse(""), Err(NameError::Empty));
    assert_eq!(ProjectSlug::parse("My-App"), Err(NameError::InvalidCharacter));
    assert_eq!(ProjectSlug::parse("2fast"), Err(NameError::MustStartWithLetter));
    assert_eq!(ProjectSlug::parse("app-"), Err(NameError::TrailingHyphen));
    assert_eq!(ProjectSlug::parse("my--app"), Err(NameError::DoubleHyphen));
    assert_eq!(ProjectSlug::parse(&"a".repeat(MAX_PROJECT_LEN + 1)), Err(NameError::TooLong));
}

#[test]
fn turns_a_branch_into_a_readable_label() {
    assert_eq!(BranchLabel::from_branch("feature/Login_v2").as_str(), "feature-login-v2");
    assert_eq!(BranchLabel::from_branch("--fix--it--").as_str(), "fix-it");
}

#[test]
fn gives_a_branch_of_two_characters_a_hash_and_leaves_its_neighbours_as_they_are() {
    for (branch, name) in [("qa", "qa"), ("v2", "v2"), ("QA", "qa"), ("xn/", "xn")] {
        let label = BranchLabel::from_branch(branch);
        let (kept, hash) = label.as_str().rsplit_once('-').unwrap();
        assert_eq!((kept, hash.len()), (name, 6), "{label}");
        assert_eq!(BranchLabel::given_before(branch).unwrap().as_str(), name);
    }
    for branch in ["q", "dev", "qa1", "q-a"] {
        assert_eq!(BranchLabel::from_branch(branch).as_str(), branch);
    }
    for branch in ["q", "dev", "qa1", "q-a", "", "///", &"a-long-branch-name".repeat(3)] {
        assert_eq!(BranchLabel::given_before(branch), None, "{branch}");
    }
    assert_eq!(BranchLabel::parse_label("qa").unwrap().as_str(), "qa", "a host given out before");
}

#[test]
fn gives_a_branch_with_no_usable_characters_a_stable_label() {
    let label = BranchLabel::from_branch("///");
    assert_eq!(label, BranchLabel::from_branch("///"));
    assert!(label.as_str().starts_with("b-"));
}

#[test]
fn keeps_long_branches_that_share_a_prefix_apart() {
    let a = BranchLabel::from_branch("feature/a-very-long-branch-name-about-checkout-one");
    let b = BranchLabel::from_branch("feature/a-very-long-branch-name-about-checkout-two");
    assert_ne!(a, b);
    assert!(a.as_str().len() <= MAX_BRANCH_LEN);
}

#[test]
fn scopes_two_projects_apart_from_their_ids() {
    let a = project_scope(&crate::ids::ProjectId::parse("prj_1").unwrap());
    let b = project_scope(&crate::ids::ProjectId::parse("prj_2").unwrap());
    assert_ne!(a, b);
    assert_eq!(a.len(), SCOPE_LEN);
    assert!(is_project_scope(&a));
    let long = project_scope(&crate::ids::ProjectId::parse("prj_k3vq9x2m7d4ha8nf").unwrap());
    assert_eq!(long, "k3vq9x2m");
}

proptest! {
    #[test]
    fn every_branch_label_is_dns_safe(branch in ".{0,120}") {
        let label = BranchLabel::from_branch(&branch);
        let text = label.as_str();
        prop_assert!(!text.is_empty() && text.len() <= MAX_BRANCH_LEN);
        prop_assert!(text.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'));
        prop_assert!(!text.starts_with('-') && !text.ends_with('-'));
        prop_assert!(!text.contains(SEPARATOR));
        prop_assert_eq!(BranchLabel::parse_label(text), Some(label.clone()));
    }

    #[test]
    fn every_valid_project_name_round_trips(name in "[a-z]([a-z0-9]|-[a-z0-9]){0,14}") {
        let slug = ProjectSlug::parse(&name).unwrap();
        prop_assert_eq!(slug.as_str(), name.as_str());
    }
}
