//! The `BillingProvider` contract: `weft_testkit::billing_provider_contract!(make())`, where the provider can also
//! play the person paying and Stripe changing a subscription (`StripeHost`), as a test sets Stripe up
//! (decision 0087).

use weft_domain::TeamId;
use weft_domain::billing::monthly;
use weft_ports::{BalanceCredit, BillingError, BillingProvider, CheckoutState, NewCheckout};

use crate::real::random_hex;

/// Stripe as a test drives it.
pub trait StripeHost: BillingProvider {
    /// The id of the plan's price, made as the operator makes it.
    fn plan_price(&self) -> String;
    /// A person pays at an open session's link: Stripe completes it and makes its subscription, active.
    fn pay(&self, session: &str);
    /// Stripe moves a subscription to `status` (`past_due`, `unpaid`, ...).
    fn set_status(&self, subscription: &str, status: &str);
    /// A session's link runs out unpaid.
    fn expire(&self, session: &str);
    /// The operator deletes a customer in Stripe's dashboard, which ends its subscriptions.
    fn delete_customer(&self, customer: &str);
}

fn team() -> TeamId {
    TeamId::parse("team_acme").unwrap()
}

fn checkout(host: &impl StripeHost, quantity: u64, customer: Option<String>) -> NewCheckout {
    NewCheckout {
        team: team(),
        price: host.plan_price(),
        quantity,
        customer,
        promo_code: None,
        success_url: "https://weft.test/team?plan=on".to_owned(),
        cancel_url: "https://weft.test/team".to_owned(),
    }
}

/// A paid plan at `quantity`: its subscription id, and its item.
async fn paid(host: &impl StripeHost, quantity: u64) -> (String, String) {
    let session = host.start_checkout(&checkout(host, quantity, None)).await.unwrap();
    host.pay(&session.id);
    let subscription = host.checkout(&session.id).await.unwrap().subscription.unwrap();
    let item = host.subscription(&subscription).await.unwrap().item.unwrap();
    (subscription, item)
}

pub async fn reads_the_plans_price(host: &impl StripeHost) {
    assert!(host.price(&host.plan_price()).await.unwrap().is_the_plan());
    assert!(matches!(host.price("price_none").await, Err(BillingError::NotFound(_))));
}

pub async fn a_checkout_is_open_until_paid_and_names_its_team(host: &impl StripeHost) {
    let session = host.start_checkout(&checkout(host, 2, None)).await.unwrap();
    assert_eq!(session.state, CheckoutState::Open);
    assert!(session.url.as_deref().is_some_and(|url| url.starts_with("http")), "a link to pay at");
    assert_eq!(session.team, Some(team()));
    assert_eq!(host.checkout(&session.id).await.unwrap(), session, "read back as it was made");
    host.pay(&session.id);
    let done = host.checkout(&session.id).await.unwrap();
    assert_eq!(done.state, CheckoutState::Complete);
    let subscription = host.subscription(&done.subscription.unwrap()).await.unwrap();
    assert_eq!(subscription.status, "active");
    assert_eq!(subscription.quantity, 2);
    assert_eq!(subscription.team, Some(team()), "the team it was made for, from its metadata");
    assert_eq!(Some(subscription.customer), done.customer);
    assert!(subscription.item.is_some());
}

pub async fn a_returning_team_keeps_its_customer(host: &impl StripeHost) {
    let (first, _) = paid(host, 1).await;
    let customer = host.subscription(&first).await.unwrap().customer;
    let again = host.start_checkout(&checkout(host, 1, Some(customer.clone()))).await.unwrap();
    host.pay(&again.id);
    let second = host.checkout(&again.id).await.unwrap().subscription.unwrap();
    assert_ne!(second, first);
    assert_eq!(host.subscription(&second).await.unwrap().customer, customer);
}

pub async fn sets_the_quantity_and_answers_the_subscription_as_it_then_is(host: &impl StripeHost) {
    let (subscription, item) = paid(host, 1).await;
    assert_eq!(host.set_quantity(&subscription, &item, 3).await.unwrap().quantity, 3);
    assert_eq!(host.subscription(&subscription).await.unwrap().quantity, 3);
}

pub async fn reads_the_status_stripe_moved_a_subscription_to(host: &impl StripeHost) {
    let (subscription, _) = paid(host, 1).await;
    host.set_status(&subscription, "past_due");
    assert_eq!(host.subscription(&subscription).await.unwrap().status, "past_due");
}

pub async fn a_cancelled_subscription_takes_no_new_quantity(host: &impl StripeHost) {
    let (subscription, item) = paid(host, 1).await;
    assert_eq!(host.cancel(&subscription).await.unwrap().status, "canceled");
    assert!(matches!(host.set_quantity(&subscription, &item, 2).await, Err(BillingError::Refused(_))));
}

pub async fn an_expired_session_has_no_link(host: &impl StripeHost) {
    let session = host.start_checkout(&checkout(host, 1, None)).await.unwrap();
    host.expire(&session.id);
    let expired = host.checkout(&session.id).await.unwrap();
    assert_eq!(expired.state, CheckoutState::Expired);
    assert_eq!(expired.url, None);
    assert_eq!(expired.subscription, None);
}

pub async fn refuses_a_code_nobody_made_before_and_as_a_session_is(host: &impl StripeHost) {
    let refused =
        |said: Result<(), BillingError>| assert!(matches!(said, Err(BillingError::Refused(_))), "{said:?}");
    refused(host.takes_code("INVALID").await);
    let with_it = NewCheckout { promo_code: Some("INVALID".to_owned()), ..checkout(host, 1, None) };
    refused(host.start_checkout(&with_it).await.map(|_| ()));
}

pub async fn ends_a_session_so_that_nobody_can_pay_at_it(host: &impl StripeHost) {
    let session = host.start_checkout(&checkout(host, 1, None)).await.unwrap();
    let ended = host.expire_checkout(&session.id).await.unwrap();
    assert_eq!((ended.state, ended.url, ended.subscription), (CheckoutState::Expired, None, None));
    assert_eq!(host.checkout(&session.id).await.unwrap().state, CheckoutState::Expired);
    assert_eq!(
        host.expire_checkout(&session.id).await.unwrap().state,
        CheckoutState::Expired,
        "ended already"
    );
    assert!(matches!(host.expire_checkout("cs_none").await, Err(BillingError::NotFound(_))));
}

pub async fn ends_no_session_that_was_paid_first(host: &impl StripeHost) {
    let session = host.start_checkout(&checkout(host, 1, None)).await.unwrap();
    host.pay(&session.id);
    let paid = host.expire_checkout(&session.id).await.unwrap();
    assert_eq!(paid.state, CheckoutState::Complete);
    assert!(paid.subscription.is_some(), "the plan it was paid for");
}

pub async fn makes_a_team_one_customer_however_often_it_is_asked(host: &impl StripeHost) {
    // A team of this run's own: Stripe remembers what it made for a day, and a process id comes back sooner.
    let team = TeamId::parse(&format!("team_{}", crate::real::random_hex(8))).unwrap();
    let made = host.make_customer(&team, None).await.unwrap();
    assert_eq!(host.make_customer(&team, None).await.unwrap(), made);
    host.delete_customer(&made);
    let next = host.make_customer(&team, Some(&made)).await.unwrap();
    assert_ne!(next, made, "one that is there, in its place");
    assert_eq!(host.make_customer(&team, Some(&made)).await.unwrap(), next, "and one alone");
}

pub async fn says_apart_that_a_customer_is_gone(host: &impl StripeHost) {
    let (subscription, _) = paid(host, 1).await;
    let customer = host.subscription(&subscription).await.unwrap().customer;
    host.delete_customer(&customer);
    assert_eq!(host.subscription(&subscription).await.unwrap().status, "canceled", "its plan ended with it");
    let gone = |said: Result<String, BillingError>| {
        assert!(matches!(said, Err(BillingError::NoCustomer(_))), "{said:?}");
    };
    for customer in [customer.as_str(), "cus_none"] {
        let again = checkout(host, 1, Some(customer.to_owned()));
        gone(host.start_checkout(&again).await.map(|session| session.id));
        gone(host.credit_balance(customer, 500, "ref_gone", "Weft referral").await);
        gone(host.portal(customer, "https://weft.test/team").await);
    }
}

pub async fn has_nothing_by_an_id_it_never_gave(host: &impl StripeHost) {
    assert!(matches!(host.checkout("cs_none").await, Err(BillingError::NotFound(_))));
    assert!(matches!(host.subscription("sub_none").await, Err(BillingError::NotFound(_))));
}

pub async fn opens_the_portal_for_a_customer(host: &impl StripeHost) {
    let (subscription, _) = paid(host, 1).await;
    let customer = host.subscription(&subscription).await.unwrap().customer;
    let url = host.portal(&customer, "https://weft.test/team").await.unwrap();
    assert!(url.starts_with("http"), "{url}");
}

pub async fn credits_a_customers_balance_idempotently(host: &impl StripeHost) {
    let customer = host.make_customer(&team(), None).await.unwrap();
    let first = host.credit_balance(&customer, 500, "ref_reward_1", "Weft referral").await.unwrap();
    let again = host.credit_balance(&customer, 500, "ref_reward_1", "Weft referral").await.unwrap();
    assert_eq!(first, again, "the same idempotency key credits once");
    assert!(
        matches!(
            host.credit_balance(&customer, 100, "ref_reward_1", "Weft referral").await,
            Err(BillingError::Refused(_))
        ),
        "and is for one amount alone"
    );
}

/// A customer of this case's own: Stripe answers a team and a key with what it first made for a day.
async fn own_customer(host: &impl StripeHost) -> String {
    host.make_customer(&TeamId::parse(&format!("team_{}", random_hex(6))).unwrap(), None).await.unwrap()
}

pub async fn lists_a_credit_as_it_was_made(host: &impl StripeHost) {
    let customer = own_customer(host).await;
    let said = "Weft referral: octocat signed up";
    let id = host.credit_balance(&customer, 500, &random_hex(6), said).await.unwrap();
    let made = BalanceCredit { id, cents: 500, description: Some(said.to_owned()) };
    assert_eq!(host.credits(&customer).await.unwrap(), [made]);
    host.delete_customer(&customer);
}

pub async fn lists_a_credit_asked_for_twice_under_one_key_once(host: &impl StripeHost) {
    let customer = own_customer(host).await;
    let key = random_hex(6);
    let id = host.credit_balance(&customer, 500, &key, "Weft referral").await.unwrap();
    host.credit_balance(&customer, 500, &key, "Weft referral").await.unwrap();
    let listed: Vec<_> = host.credits(&customer).await.unwrap().into_iter().map(|c| c.id).collect();
    assert_eq!(listed, [id]);
    host.delete_customer(&customer);
}

pub async fn lists_no_credit_of_another_customer(host: &impl StripeHost) {
    let (credited, other) = (own_customer(host).await, own_customer(host).await);
    host.credit_balance(&credited, 500, &random_hex(6), "Weft referral").await.unwrap();
    assert_eq!(host.credits(&other).await.unwrap(), [], "a customer without credits has none");
    assert_eq!(host.credits(&credited).await.unwrap().len(), 1);
    host.delete_customer(&credited);
    host.delete_customer(&other);
}

pub async fn lists_no_credits_of_a_customer_that_is_gone(host: &impl StripeHost) {
    let gone = own_customer(host).await;
    host.credit_balance(&gone, 500, &random_hex(6), "Weft referral").await.unwrap();
    host.delete_customer(&gone);
    for customer in [gone.as_str(), "cus_none"] {
        let said = host.credits(customer).await;
        assert!(matches!(said, Err(BillingError::NoCustomer(_))), "{said:?}");
    }
}

/// The customer who paid for a plan at `quantity`, and the plan's subscription.
async fn payer(host: &impl StripeHost, quantity: u64) -> (String, String) {
    let (subscription, _) = paid(host, quantity).await;
    (host.subscription(&subscription).await.unwrap().customer, subscription)
}

pub async fn lists_the_paid_invoice_of_a_plan_paid_for_at_a_checkout(host: &impl StripeHost) {
    let (customer, subscription) = payer(host, 3).await;
    let listed = host.paid_invoices(&customer).await.unwrap();
    let read: Vec<_> = listed.iter().map(|i| (i.subscription.as_deref(), i.cents)).collect();
    assert_eq!(read, [(Some(subscription.as_str()), monthly(3).cents)]);
}

pub async fn lists_no_paid_invoice_of_another_customer(host: &impl StripeHost) {
    let ((one, ones), (other, others)) = (payer(host, 1).await, payer(host, 1).await);
    for (customer, subscription) in [(one, ones), (other, others)] {
        let listed = host.paid_invoices(&customer).await.unwrap();
        let read: Vec<_> = listed.into_iter().map(|invoice| invoice.subscription).collect();
        assert_eq!(read, [Some(subscription)]);
    }
}

pub async fn lists_no_paid_invoice_of_a_customer_who_paid_nothing(host: &impl StripeHost) {
    let customer = own_customer(host).await;
    assert_eq!(host.paid_invoices(&customer).await.unwrap(), []);
    host.delete_customer(&customer);
}

pub async fn lists_no_paid_invoices_of_a_customer_stripe_does_not_have(host: &impl StripeHost) {
    let said = host.paid_invoices("cus_none").await;
    assert!(matches!(said, Err(BillingError::NoCustomer(_))), "{said:?}");
}

#[macro_export]
macro_rules! billing_provider_contract {
    (async $make:expr, $run:path) => {
        mod billing_provider_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(billing_provider; async $make, $run;
                reads_the_plans_price, a_checkout_is_open_until_paid_and_names_its_team,
                a_returning_team_keeps_its_customer, sets_the_quantity_and_answers_the_subscription_as_it_then_is,
                reads_the_status_stripe_moved_a_subscription_to, a_cancelled_subscription_takes_no_new_quantity,
                an_expired_session_has_no_link,
                refuses_a_code_nobody_made_before_and_as_a_session_is, ends_a_session_so_that_nobody_can_pay_at_it,
                ends_no_session_that_was_paid_first, makes_a_team_one_customer_however_often_it_is_asked, has_nothing_by_an_id_it_never_gave, opens_the_portal_for_a_customer,
                credits_a_customers_balance_idempotently, says_apart_that_a_customer_is_gone,
                lists_a_credit_as_it_was_made, lists_a_credit_asked_for_twice_under_one_key_once,
                lists_no_credit_of_another_customer, lists_no_credits_of_a_customer_that_is_gone,
                lists_the_paid_invoice_of_a_plan_paid_for_at_a_checkout, lists_no_paid_invoice_of_another_customer,
                lists_no_paid_invoice_of_a_customer_who_paid_nothing,
                lists_no_paid_invoices_of_a_customer_stripe_does_not_have);
        }
    };
    ($make:expr) => {
        mod billing_provider_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(billing_provider; sync $make;
                reads_the_plans_price, a_checkout_is_open_until_paid_and_names_its_team,
                a_returning_team_keeps_its_customer, sets_the_quantity_and_answers_the_subscription_as_it_then_is,
                reads_the_status_stripe_moved_a_subscription_to, a_cancelled_subscription_takes_no_new_quantity,
                an_expired_session_has_no_link,
                refuses_a_code_nobody_made_before_and_as_a_session_is, ends_a_session_so_that_nobody_can_pay_at_it,
                ends_no_session_that_was_paid_first, makes_a_team_one_customer_however_often_it_is_asked, has_nothing_by_an_id_it_never_gave, opens_the_portal_for_a_customer,
                credits_a_customers_balance_idempotently, says_apart_that_a_customer_is_gone,
                lists_a_credit_as_it_was_made, lists_a_credit_asked_for_twice_under_one_key_once,
                lists_no_credit_of_another_customer, lists_no_credits_of_a_customer_that_is_gone,
                lists_the_paid_invoice_of_a_plan_paid_for_at_a_checkout, lists_no_paid_invoice_of_another_customer,
                lists_no_paid_invoice_of_a_customer_who_paid_nothing,
                lists_no_paid_invoices_of_a_customer_stripe_does_not_have);
        }
    };
}
