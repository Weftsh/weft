use super::*;
use crate::GitHubLogin;

fn login(s: &str) -> GitHubLogin {
    GitHubLogin::parse(s).unwrap()
}

#[test]
fn accepts_minted_codes_and_refuses_urls_and_short_strings() {
    let code = mint_code(b"wbt_test_token_000001_extra");
    assert_eq!(code.len(), CODE_LEN);
    assert!(is_referral_code(&code));
    assert!(!is_referral_code("https://google.com"));
    assert!(!is_referral_code("ab"));
    assert!(!is_referral_code("ABC12345"));
    assert!(referral_code_of(Some(&code)).unwrap().is_ok());
    assert!(referral_code_of(Some("https://x")).unwrap().is_err());
    assert!(referral_code_of(None).is_none());
}

fn pending() -> Referral {
    Referral {
        id: "ref_1".into(),
        referrer: login("octocat"),
        referred_team: TeamId::own(&login("hubot")),
        referred_login: login("hubot"),
        code: "abcdefghjk".into(),
        standing: ReferralStanding::Pending,
        amount_cents: reward_cents(),
        award_customer: None,
        award_moved_to: None,
        stripe_balance_tx: None,
        created_at: Timestamp::from_millis(1),
        credited_at: None,
    }
}

/// The keys every release has sent: another for the same customer would credit it twice.
#[test]
fn a_credit_is_for_the_customer_it_moved_to_under_a_key_that_names_it() {
    let told = |referral: &Referral| (referral.credit_customer().map(str::to_owned), referral.credit_key());
    let customer = |id: &str| Some(id.to_owned());
    assert_eq!(told(&pending()), (None, "ref_1".to_owned()));
    let first = Referral { award_customer: customer("cus_a"), ..pending() };
    assert_eq!(told(&first), (customer("cus_a"), "ref_1".to_owned()));
    let moved = Referral { award_moved_to: customer("cus_b"), ..first.clone() };
    assert_eq!(told(&moved), (customer("cus_b"), "ref_1-cus_b".to_owned()));
    let back = Referral { award_moved_to: customer("cus_a"), ..first };
    assert_eq!(told(&back), (customer("cus_a"), "ref_1".to_owned()), "the first has one key");
}

#[test]
fn refuses_self_referral_and_counts_credited_as_free_months() {
    let a = login("octocat");
    let b = login("hubot");
    assert!(is_self_referral(&a, &a));
    assert!(!is_self_referral(&a, &b));
    assert_eq!(reward_cents(), 500);
    let pending = pending();
    let credited = Referral {
        standing: ReferralStanding::Credited,
        stripe_balance_tx: Some("cbt_1".into()),
        credited_at: Some(Timestamp::from_millis(2)),
        ..pending.clone()
    };
    let stats = ReferralStats::from_referrals(&[pending.clone(), credited.clone()]);
    assert_eq!(stats, ReferralStats { signed_up: 2, converted: 1, free_months: 1, earned_cents: 500 });
    let discounted = Referral { amount_cents: 100, ..credited.clone() };
    let stats = ReferralStats::from_referrals(&[credited, discounted, pending]);
    assert_eq!(stats, ReferralStats { signed_up: 3, converted: 2, free_months: 1, earned_cents: 600 });
}

#[test]
fn credits_a_whole_month_for_a_month_paid_in_full_or_more() {
    assert_eq!((credit_for(500), credit_for(800), credit_for(i64::MAX)), (500, 500, 500));
    assert_eq!((credit_for(100), credit_for(0), credit_for(-500)), (100, 0, 0));
}

proptest::proptest! {
    #[test]
    fn never_credits_more_than_was_paid(amount_paid: i64) {
        let credited = credit_for(amount_paid);
        proptest::prop_assert!(credited <= reward_cents());
        proptest::prop_assert!(i64::try_from(credited).unwrap() <= amount_paid.max(0));
    }
}

#[test]
fn share_link_uses_weft_sh_path() {
    assert_eq!(share_path("abcdefghjk"), "/r/abcdefghjk");
    assert_eq!(share_link("abcdefghjk"), "https://weft.sh/r/abcdefghjk");
}

#[test]
fn mint_code_differs_when_only_the_token_suffix_changes() {
    let a = mint_code(b"wbt_test_token_000000");
    let b = mint_code(b"wbt_test_token_000001");
    assert_ne!(a, b);
    assert!(is_referral_code(&a) && is_referral_code(&b));
}
