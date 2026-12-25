//! `FakeStripe`'s paid invoices: one for each payment at its checkout, and any a test puts there.

use std::time::Duration;

use weft_domain::billing::monthly;
use weft_domain::{Discount, Timestamp};
use weft_ports::{BillingError, CollectedInvoice, Subscription};

use crate::billing::Held;
use crate::{FakeStripe, lock};

/// `cents` after `discount`, as Stripe takes it off an invoice.
fn less(cents: u64, discount: &Discount) -> u64 {
    let percent = u64::from(discount.percent_off.unwrap_or(0));
    cents.saturating_sub(cents * percent / 10_000).saturating_sub(discount.amount_off.unwrap_or(0))
}

impl Held {
    /// The invoice of a plan's first month. The fake has no clock: it is paid a second after the invoice paid last.
    pub(crate) fn collect_first_month(&mut self, plan: &Subscription) {
        let cents = plan.discounts.iter().fold(monthly(plan.quantity).cents, less);
        let last = self.invoices.iter().map(|(_, invoice)| invoice.paid_at).max().unwrap_or_default();
        self.collect(&plan.customer, Some(&plan.id), cents, last.plus(Duration::from_secs(1)));
    }

    fn collect(
        &mut self,
        customer: &str,
        subscription: Option<&str>,
        cents: u64,
        paid_at: Timestamp,
    ) -> String {
        let id = self.id("in");
        let subscription = subscription.map(str::to_owned);
        self.invoices
            .push((customer.to_owned(), CollectedInvoice { id: id.clone(), subscription, cents, paid_at }));
        id
    }

    pub(crate) fn paid_by(&self, customer: &str) -> Result<Vec<CollectedInvoice>, BillingError> {
        self.unlisted.clone().map_or(Ok(()), Err)?;
        self.has_customer(customer)?;
        let theirs = self.invoices.iter().filter(|(whose, _)| whose == customer);
        let mut paid: Vec<_> = theirs.map(|(_, invoice)| invoice.clone()).collect();
        paid.sort_by_key(|invoice| invoice.paid_at);
        Ok(paid)
    }
}

impl FakeStripe {
    /// Reading a customer's invoices fails with `error` from now on, or no more.
    pub fn invoices_fail(&self, error: Option<BillingError>) {
        lock(&self.0).unlisted = error;
    }

    /// Reading `customer`'s invoices never answers from now on.
    pub fn never_answers_about(&self, customer: &str) {
        lock(&self.0).silent.insert(customer.to_owned());
    }

    /// `customer` paid an invoice of `cents` at `paid_at`, for `subscription` or for none: its id. No event is sent.
    pub fn paid_invoice(
        &self,
        customer: &str,
        subscription: Option<&str>,
        cents: u64,
        paid_at: Timestamp,
    ) -> String {
        lock(&self.0).collect(customer, subscription, cents, paid_at)
    }
}
