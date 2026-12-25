//! Hosted billing as the control plane holds it (decision 0087): Stripe behind one object-safe trait, so a test runs
//! on `FakeStripe` and the operator's control plane on `weft-adapter-stripe`; each team's plan over this control
//! plane's stores; and the half-minute pass that keeps each plan's quantity to the team's connected servers. What a
//! call borrows is copied, so the boxed future borrows the provider alone.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use weft_adapter_crypto::HmacSha256;
use weft_application::{Billing, Passed, PlanError, PlanMoved, Rereads};
use weft_domain::{Activity, NeedsPlan, PriceTiers, Project, ServerCap, TeamId};
use weft_ports::{
    ActivityStore, BalanceCredit, BillingError, BillingEvents, BillingProvider, CheckoutSession, Clock,
    CollectedInvoice, MessageAuth, NewCheckout, Subscription,
};

use crate::autoscaler::EVERY;
use crate::state::{AppState, Stores};
use crate::stripe_endpoint::ListEndpoints;

/// The events the webhook acts on, so what the operator's endpoint at Stripe must send. What one that is not sent would
/// have told is found later, by the passes that read plans again (`run`) and ask who of the referred has paid
/// (`crate::referral_pass`). `cargo xtask check` holds docs/self-hosting.md and tools/stripe-test.sh to this list.
pub const STRIPE_EVENTS: [&str; 5] = [
    "checkout.session.completed",
    "customer.subscription.created",
    "customer.subscription.updated",
    "customer.subscription.deleted",
    "invoice.paid",
];

type Pending<'a, T> = Pin<Box<dyn Future<Output = Result<T, BillingError>> + Send + 'a>>;

trait RunBilling: Send + Sync {
    fn price_owned(&self, id: String) -> Pending<'_, PriceTiers>;
    fn takes_code_owned(&self, code: String) -> Pending<'_, ()>;
    fn start_checkout_owned(&self, checkout: NewCheckout) -> Pending<'_, CheckoutSession>;
    fn checkout_owned(&self, id: String) -> Pending<'_, CheckoutSession>;
    fn expire_checkout_owned(&self, id: String) -> Pending<'_, CheckoutSession>;
    fn subscription_owned(&self, id: String) -> Pending<'_, Subscription>;
    fn set_quantity_owned(
        &self,
        subscription: String,
        item: String,
        quantity: u64,
    ) -> Pending<'_, Subscription>;
    fn cancel_owned(&self, subscription: String) -> Pending<'_, Subscription>;
    fn portal_owned(&self, customer: String, return_url: String) -> Pending<'_, String>;
    fn make_customer_owned(&self, team: TeamId, gone: Option<String>) -> Pending<'_, String>;
    fn credit_balance_owned(
        &self,
        customer: String,
        cents: u64,
        idempotency_key: String,
        description: String,
    ) -> Pending<'_, String>;
    fn credits_owned(&self, customer: String) -> Pending<'_, Vec<BalanceCredit>>;
    fn paid_invoices_owned(&self, customer: String) -> Pending<'_, Vec<CollectedInvoice>>;
}

impl<T: BillingProvider> RunBilling for T {
    fn price_owned(&self, id: String) -> Pending<'_, PriceTiers> {
        Box::pin(async move { self.price(&id).await })
    }

    fn takes_code_owned(&self, code: String) -> Pending<'_, ()> {
        Box::pin(async move { self.takes_code(&code).await })
    }

    fn start_checkout_owned(&self, checkout: NewCheckout) -> Pending<'_, CheckoutSession> {
        Box::pin(async move { self.start_checkout(&checkout).await })
    }

    fn checkout_owned(&self, id: String) -> Pending<'_, CheckoutSession> {
        Box::pin(async move { self.checkout(&id).await })
    }

    fn expire_checkout_owned(&self, id: String) -> Pending<'_, CheckoutSession> {
        Box::pin(async move { self.expire_checkout(&id).await })
    }

    fn subscription_owned(&self, id: String) -> Pending<'_, Subscription> {
        Box::pin(async move { self.subscription(&id).await })
    }

    fn set_quantity_owned(
        &self,
        subscription: String,
        item: String,
        quantity: u64,
    ) -> Pending<'_, Subscription> {
        Box::pin(async move { self.set_quantity(&subscription, &item, quantity).await })
    }

    fn cancel_owned(&self, subscription: String) -> Pending<'_, Subscription> {
        Box::pin(async move { self.cancel(&subscription).await })
    }

    fn portal_owned(&self, customer: String, return_url: String) -> Pending<'_, String> {
        Box::pin(async move { self.portal(&customer, &return_url).await })
    }

    fn make_customer_owned(&self, team: TeamId, gone: Option<String>) -> Pending<'_, String> {
        Box::pin(async move { self.make_customer(&team, gone.as_deref()).await })
    }

    fn credit_balance_owned(
        &self,
        customer: String,
        cents: u64,
        idempotency_key: String,
        description: String,
    ) -> Pending<'_, String> {
        Box::pin(async move { self.credit_balance(&customer, cents, &idempotency_key, &description).await })
    }

    fn credits_owned(&self, customer: String) -> Pending<'_, Vec<BalanceCredit>> {
        Box::pin(async move { self.credits(&customer).await })
    }

    fn paid_invoices_owned(&self, customer: String) -> Pending<'_, Vec<CollectedInvoice>> {
        Box::pin(async move { self.paid_invoices(&customer).await })
    }
}

/// Stripe, shared by every request.
#[derive(Clone)]
pub struct Stripe(Arc<dyn RunBilling>);

impl std::fmt::Debug for Stripe {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Stripe").finish_non_exhaustive()
    }
}

impl BillingProvider for Stripe {
    fn price(&self, id: &str) -> impl Future<Output = Result<PriceTiers, BillingError>> + Send {
        self.0.price_owned(id.to_owned())
    }

    fn takes_code(&self, code: &str) -> impl Future<Output = Result<(), BillingError>> + Send {
        self.0.takes_code_owned(code.to_owned())
    }

    fn start_checkout(
        &self,
        checkout: &NewCheckout,
    ) -> impl Future<Output = Result<CheckoutSession, BillingError>> + Send {
        self.0.start_checkout_owned(checkout.clone())
    }

    fn checkout(&self, id: &str) -> impl Future<Output = Result<CheckoutSession, BillingError>> + Send {
        self.0.checkout_owned(id.to_owned())
    }

    fn expire_checkout(
        &self,
        id: &str,
    ) -> impl Future<Output = Result<CheckoutSession, BillingError>> + Send {
        self.0.expire_checkout_owned(id.to_owned())
    }

    fn subscription(&self, id: &str) -> impl Future<Output = Result<Subscription, BillingError>> + Send {
        self.0.subscription_owned(id.to_owned())
    }

    fn set_quantity(
        &self,
        subscription: &str,
        item: &str,
        quantity: u64,
    ) -> impl Future<Output = Result<Subscription, BillingError>> + Send {
        self.0.set_quantity_owned(subscription.to_owned(), item.to_owned(), quantity)
    }

    fn cancel(&self, subscription: &str) -> impl Future<Output = Result<Subscription, BillingError>> + Send {
        self.0.cancel_owned(subscription.to_owned())
    }

    fn portal(
        &self,
        customer: &str,
        return_url: &str,
    ) -> impl Future<Output = Result<String, BillingError>> + Send {
        self.0.portal_owned(customer.to_owned(), return_url.to_owned())
    }

    fn make_customer(
        &self,
        team: &TeamId,
        gone: Option<&str>,
    ) -> impl Future<Output = Result<String, BillingError>> + Send {
        self.0.make_customer_owned(team.clone(), gone.map(str::to_owned))
    }

    fn credit_balance(
        &self,
        customer: &str,
        cents: u64,
        idempotency_key: &str,
        description: &str,
    ) -> impl Future<Output = Result<String, BillingError>> + Send {
        self.0.credit_balance_owned(
            customer.to_owned(),
            cents,
            idempotency_key.to_owned(),
            description.to_owned(),
        )
    }

    fn credits(
        &self,
        customer: &str,
    ) -> impl Future<Output = Result<Vec<BalanceCredit>, BillingError>> + Send {
        self.0.credits_owned(customer.to_owned())
    }

    fn paid_invoices(
        &self,
        customer: &str,
    ) -> impl Future<Output = Result<Vec<CollectedInvoice>, BillingError>> + Send {
        self.0.paid_invoices_owned(customer.to_owned())
    }
}

/// What a control plane that bills holds: Stripe, the check on its webhook's signatures, the operator's price, and
/// where Stripe sends a person back to.
#[derive(Clone)]
pub struct Billed {
    pub(crate) stripe: Stripe,
    /// The webhook endpoints of the operator's account, for the check on them (`crate::stripe_endpoint`).
    pub(crate) endpoints: Arc<dyn ListEndpoints>,
    /// HMAC-SHA256 under the webhook secret, whole (`whsec_...`), as Stripe signs.
    pub(crate) webhook: Arc<dyn MessageAuth>,
    /// Told as an event of Stripe's is kept, for the loop that handles it (`crate::stripe_events`).
    pub(crate) kept: Arc<tokio::sync::Notify>,
    pub(crate) price: String,
    /// The dashboard's Plan tab.
    pub(crate) return_url: String,
    /// The Plan tab, told the person paid.
    pub(crate) paid_url: String,
}

impl std::fmt::Debug for Billed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Billed").field("price", &self.price).finish_non_exhaustive()
    }
}

/// A team's plan over this control plane's stores and Stripe.
pub type BillingOf<'a, S> = Billing<
    'a,
    <S as Stores>::Billing,
    Stripe,
    <S as Stores>::Servers,
    <S as Stores>::Clouds,
    <S as Stores>::Projects,
    <S as Stores>::Deployments,
    <S as Stores>::Activity,
    dyn Clock,
>;

impl<S: Stores> AppState<S> {
    /// Bills through `stripe` at `price` (decision 0087), checking webhook deliveries with `webhook_secret`. The
    /// test's own handle on a fake stays with the caller.
    #[must_use]
    pub fn with_stripe(
        mut self,
        stripe: Arc<impl BillingProvider + BillingEvents + 'static>,
        webhook_secret: &str,
        price: &str,
    ) -> Self {
        self.stripe = Some(Billed {
            endpoints: stripe.clone(),
            stripe: Stripe(stripe),
            webhook: Arc::new(HmacSha256::new(webhook_secret)),
            kept: Arc::default(),
            price: price.to_owned(),
            return_url: format!("{}/team/?tab=plan", self.public_url),
            paid_url: format!("{}/team/?tab=plan&paid=1", self.public_url),
        });
        self
    }

    /// Every team's plan, when this control plane bills; `None` charges, asks for and refuses nothing.
    pub fn plan(&self) -> Option<BillingOf<'_, S>> {
        let billed = self.stripe.as_ref()?;
        Some(Billing {
            store: &*self.billing,
            stripe: &billed.stripe,
            servers: &*self.servers,
            clouds: &*self.clouds,
            projects: &*self.projects,
            deployments: &*self.deployments,
            activity: &*self.activity,
            clock: &*self.clock,
            price: &billed.price,
            return_url: &billed.return_url,
            paid_url: &billed.paid_url,
        })
    }

    /// Whether `team` may start a new build (decision 0087): always, on a control plane that does not bill.
    pub(crate) async fn may_build(&self, team: &TeamId) -> Result<(), PlanError> {
        match self.plan() {
            Some(plan) => plan.may_build(team).await,
            None => Ok(()),
        }
    }

    /// Whether `team` may add one more server, and what the store that keeps it holds the team to: always and to
    /// nothing, on a control plane that does not bill.
    pub(crate) async fn may_add_server(&self, team: &TeamId) -> Result<Option<ServerCap>, PlanError> {
        match self.plan() {
            Some(plan) => plan.may_add_server(team).await,
            None => Ok(None),
        }
    }

    /// Why a push to `branch` of `project` builds nothing, if it may not build: nobody is there to read a refusal,
    /// so the team's activity log says it, once per push.
    pub(crate) async fn held_push(
        &self,
        project: &Project,
        branch: &str,
    ) -> Result<Option<NeedsPlan>, PlanError> {
        let why = match self.may_build(&project.team).await {
            Ok(()) => return Ok(None),
            Err(PlanError::NeedsPlan(why)) => why,
            Err(other) => return Err(other),
        };
        let entry = Activity {
            team: project.team.clone(),
            at: self.clock.now(),
            by: "github".to_owned(),
            what: format!("held back a push to {branch} of {}", project.name),
            why: why.to_string(),
            done: false,
        };
        self.activity.record(entry).await.map_err(|e| PlanError::Unavailable(e.to_string()))?;
        Ok(Some(why))
    }

    /// `plan_started` or `plan_lapsed` for `team`, when its plan moved to one (decision 0087).
    pub(crate) fn capture_plan(&self, team: &TeamId, moved: Option<PlanMoved>) {
        let event = match moved {
            Some(PlanMoved::Started) => "plan_started",
            Some(PlanMoved::Lapsed) => "plan_lapsed",
            Some(PlanMoved::Declined) | None => return,
        };
        self.capture_with_price(team, event);
    }
}

/// Brings every team's quantity to its connected servers every `EVERY` until the process stops, and reads again the
/// plans past their period, saying in its log what it set, what a plan had moved to and what it could not do.
pub async fn run<S: Stores>(state: AppState<S>) {
    let mut reads = Rereads::default();
    loop {
        tokio::time::sleep(EVERY).await;
        let Some(plan) = state.plan() else { return };
        let passed = match plan.pass(&mut reads).await {
            Ok(passed) => passed,
            Err(error) => {
                tracing::error!(%error, "no team's plan was looked after");
                continue;
            }
        };
        for (team, outcome) in passed {
            match outcome {
                Ok(Passed { quantity, moved }) => {
                    say(&team, quantity, moved);
                    state.capture_plan(&team, moved);
                }
                Err(error) => tracing::error!(%team, %error, "a team's plan was not looked after"),
            }
        }
    }
}

/// Says what a pass did for `team`: the quantity it set, and what its plan had moved to.
fn say(team: &TeamId, quantity: Option<u64>, moved: Option<PlanMoved>) {
    if let Some(quantity) = quantity {
        tracing::info!(%team, quantity, "a plan's quantity was set");
    }
    if let Some(moved) = moved {
        tracing::info!(%team, moved = moved.as_str(), "a plan read again had moved");
    }
}
