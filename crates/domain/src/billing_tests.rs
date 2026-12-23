use super::*;

#[test]
fn a_month_is_five_dollars_with_two_servers_and_three_for_each_after() {
    assert_eq!(monthly(0).words(), "$5.00");
    assert_eq!(monthly(1).words(), "$5.00");
    assert_eq!(monthly(2).words(), "$5.00");
    assert_eq!(monthly(3).words(), "$8.00");
    assert_eq!(monthly(10).words(), "$29.00");
}

#[test]
fn the_quantity_is_the_servers_and_never_less_than_one() {
    assert_eq!(quantity(0), 1);
    assert_eq!(quantity(1), 1);
    assert_eq!(quantity(3), 3);
}

#[test]
fn the_graduated_price_charges_what_weft_shows_at_every_count() {
    let plan = PriceTiers::plan();
    for servers in 0..20 {
        let units = quantity(servers);
        let mut cents = 0;
        let mut below = 0;
        for tier in &plan.tiers {
            let top = tier.up_to.unwrap_or(u64::MAX);
            if units > below {
                cents += tier.flat_cents + (units.min(top) - below) * tier.unit_cents;
            }
            below = top;
        }
        assert_eq!(cents, monthly(servers).cents, "{servers} servers");
    }
}

#[test]
fn only_the_plan_is_the_plan() {
    assert!(PriceTiers::plan().is_the_plan());
    assert!(PriceTiers { currency: "USD".to_owned(), ..PriceTiers::plan() }.is_the_plan());
    assert!(!PriceTiers { currency: "eur".to_owned(), ..PriceTiers::plan() }.is_the_plan());
    assert!(!PriceTiers { interval: "year".to_owned(), ..PriceTiers::plan() }.is_the_plan());
    assert!(!PriceTiers { graduated: false, ..PriceTiers::plan() }.is_the_plan());
    assert!(!PriceTiers { interval_count: 3, ..PriceTiers::plan() }.is_the_plan(), "every three months");
    assert!(
        !PriceTiers { licensed: false, ..PriceTiers::plan() }.is_the_plan(),
        "by usage, which nobody reports"
    );
    let mut dearer = PriceTiers::plan();
    dearer.tiers[1].unit_cents = 400;
    assert!(!dearer.is_the_plan());
    let mut flat = PriceTiers::plan();
    flat.tiers.truncate(1);
    assert!(!flat.is_the_plan());
}

#[test]
fn reads_stripes_statuses_as_decision_0087_says() {
    assert_eq!(PlanStanding::from_stripe("active"), Some(PlanStanding::Active));
    assert_eq!(PlanStanding::from_stripe("trialing"), Some(PlanStanding::Active));
    assert_eq!(PlanStanding::from_stripe("past_due"), Some(PlanStanding::PastDue));
    assert_eq!(PlanStanding::from_stripe("incomplete"), Some(PlanStanding::Incomplete));
    for lapsed in ["unpaid", "canceled", "incomplete_expired", "paused"] {
        assert_eq!(PlanStanding::from_stripe(lapsed), Some(PlanStanding::Lapsed), "{lapsed}");
    }
    for unknown in ["a_status_stripe_adds_later", ""] {
        assert_eq!(PlanStanding::from_stripe(unknown), None, "{unknown:?} is not a reason to stop a plan");
    }
    assert!(PlanStanding::Active.is_on() && PlanStanding::PastDue.is_on());
    assert!(
        !PlanStanding::None.is_on() && !PlanStanding::Incomplete.is_on() && !PlanStanding::Lapsed.is_on()
    );
}

#[test]
fn a_standing_reads_back_as_written() {
    for standing in [
        PlanStanding::None,
        PlanStanding::Incomplete,
        PlanStanding::Active,
        PlanStanding::PastDue,
        PlanStanding::Lapsed,
    ] {
        assert_eq!(PlanStanding::parse(standing.as_str()), Some(standing));
    }
    assert_eq!(PlanStanding::parse("canceled"), None);
}

#[test]
fn no_card_until_the_first_app_is_live() {
    assert_eq!(may_build(PlanStanding::None, false), Ok(()));
    assert_eq!(may_build(PlanStanding::None, true), Err(NeedsPlan::FirstAppLive));
    assert_eq!(may_build(PlanStanding::Incomplete, true), Err(NeedsPlan::FirstAppLive));
    assert_eq!(may_build(PlanStanding::Active, true), Ok(()));
    assert_eq!(may_build(PlanStanding::PastDue, true), Ok(()));
    assert_eq!(may_build(PlanStanding::Lapsed, false), Err(NeedsPlan::Lapsed));
}

#[test]
fn a_deploy_accepted_goes_on_while_no_other_app_is_live_or_on_the_plan() {
    let app =
        |branch: &str| BranchApp { project: ProjectId::parse("prj_1").unwrap(), branch: branch.to_owned() };
    let (main, login) = (app("main"), app("login"));
    let live = [main.clone()];
    for off in [PlanStanding::None, PlanStanding::Incomplete, PlanStanding::Lapsed] {
        assert_eq!(may_go_on(off, &[], &login), Ok(()), "{off:?}: nothing is live");
        assert_eq!(may_go_on(off, &live, &main), Ok(()), "{off:?}: the app that is live");
        assert!(may_go_on(off, &live, &login).is_err(), "{off:?}: another");
    }
    assert_eq!(may_go_on(PlanStanding::None, &live, &login), Err(NeedsPlan::FirstAppLive));
    assert_eq!(may_go_on(PlanStanding::Lapsed, &live, &login), Err(NeedsPlan::Lapsed));
    assert_eq!(may_go_on(PlanStanding::PastDue, &live, &login), Ok(()));
}

#[test]
fn two_servers_without_a_card_and_any_number_on_the_plan() {
    for standing in [PlanStanding::None, PlanStanding::Incomplete] {
        let cap = server_cap(standing).unwrap();
        assert_eq!((cap.one_more(0), cap.one_more(1)), (Ok(()), Ok(())), "{standing:?}");
        assert_eq!(cap.one_more(2), Err(NeedsPlan::ThirdServer), "{standing:?}");
    }
    assert_eq!((server_cap(PlanStanding::Active), server_cap(PlanStanding::PastDue)), (None, None));
    assert_eq!(server_cap(PlanStanding::Lapsed).unwrap().one_more(0), Err(NeedsPlan::Lapsed));
}

#[test]
fn says_what_to_do_in_the_words_the_scenarios_hold() {
    assert_eq!(
        NeedsPlan::FirstAppLive.to_string(),
        "Your first app is live. Add a card to keep deploying: $5 a month with 2 servers (weft billing checkout)"
    );
    assert_eq!(
        NeedsPlan::ThirdServer.to_string(),
        "A third server needs a plan: $5 a month with 2 servers, $3 for each after (weft billing checkout)"
    );
}

#[test]
fn any_plan_that_has_not_ended_for_good_is_cancelled_before_another() {
    assert!(is_over("canceled") && is_over("incomplete_expired"));
    for alive in ["unpaid", "paused", "incomplete", "past_due", "active", "a_status_stripe_adds_later"] {
        assert!(!is_over(alive), "{alive}");
    }
}

#[test]
fn an_event_is_tried_again_soon_and_then_ever_less_often_but_at_least_every_hour() {
    let seconds: Vec<u64> = (0..=4).map(|tries| stripe_retry_after(tries).as_secs()).collect();
    assert_eq!(seconds, [5, 5, 10, 20, 40]);
    assert_eq!(stripe_retry_after(10).as_secs(), 2_560);
    assert_eq!(stripe_retry_after(11).as_secs(), 3_600);
    assert_eq!(stripe_retry_after(u32::MAX).as_secs(), 3_600);
}
