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

#[test]
fn refuses_self_referral_and_counts_credited_as_free_months() {
    let a = login("octocat");
    let b = login("hubot");
    assert!(is_self_referral(&a, &a));
    assert!(!is_self_referral(&a, &b));
    assert_eq!(reward_cents(), 500);
    let pending = Referral {
        id: "ref_1".into(),
        referrer: a,
        referred_team: TeamId::own(&b),
        referred_login: b.clone(),
        code: "abcdefghjk".into(),
        standing: ReferralStanding::Pending,
        amount_cents: reward_cents(),
        stripe_balance_tx: None,
        created_at: Timestamp::from_millis(1),
        credited_at: None,
    };
    let credited = Referral {
        standing: ReferralStanding::Credited,
        stripe_balance_tx: Some("cbt_1".into()),
        credited_at: Some(Timestamp::from_millis(2)),
        ..pending.clone()
    };
    let stats = ReferralStats::from_referrals(&[pending, credited]);
    assert_eq!(stats, ReferralStats { signed_up: 2, converted: 1, free_months: 1 });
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
