//! `FakeStripe`'s credits on a customer's balance, and the keys they were made under (decision 0198).

use std::collections::BTreeMap;

use weft_ports::{BalanceCredit, BillingError};

use crate::billing::Held;
use crate::{FakeStripe, lock};

/// Whose balance a call credited, and by how many cents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credited {
    pub customer: String,
    pub cents: u64,
}

impl Held {
    pub(crate) fn credit(
        &mut self,
        customer: &str,
        cents: u64,
        idempotency_key: &str,
        description: &str,
    ) -> Result<String, BillingError> {
        self.has_customer(customer)?;
        let asked = Credited { customer: customer.to_owned(), cents };
        if let Some((credited, id)) = self.balance_credits.get(idempotency_key) {
            if *credited != asked {
                return Err(BillingError::Refused(
                    "Keys for idempotent requests can only be used with the same parameters they were first used with."
                        .to_owned(),
                ));
            }
            return Ok(id.clone());
        }
        let id = self.id("cbt");
        let made = BalanceCredit { id: id.clone(), cents, description: Some(description.to_owned()) };
        self.credits.push((asked.clone(), made));
        self.balance_credits.insert(idempotency_key.to_owned(), (asked, id.clone()));
        Ok(id)
    }

    pub(crate) fn credits_of(&self, customer: &str) -> Result<Vec<BalanceCredit>, BillingError> {
        self.unread.clone().map_or(Ok(()), Err)?;
        if let Some((_, error)) = self.unread_of.as_ref().filter(|(unread, _)| unread == customer) {
            return Err(error.clone());
        }
        self.has_customer(customer)?;
        let theirs = self.credits.iter().rev().filter(|(credited, _)| credited.customer == customer);
        Ok(theirs.map(|(_, made)| made.clone()).collect())
    }
}

impl FakeStripe {
    /// Reading a customer's credits fails with `error` from now on, or no more.
    pub fn credits_fail(&self, error: Option<BillingError>) {
        lock(&self.0).unread = error;
    }

    /// Reading the credits of `customer` alone fails with `error` from now on, or no more.
    pub fn credits_fail_of(&self, customer: &str, error: Option<BillingError>) {
        lock(&self.0).unread_of = error.map(|error| (customer.to_owned(), error));
    }

    /// Every idempotency key is forgotten, as Stripe may after 24 hours: the same call then makes another.
    pub fn forget_keys(&self) {
        let mut held = lock(&self.0);
        held.balance_credits.clear();
        held.made_for.clear();
    }

    /// Balance transaction ids credited under each idempotency key, for tests.
    pub fn balance_credits(&self) -> BTreeMap<String, String> {
        lock(&self.0).balance_credits.iter().map(|(key, (_, id))| (key.clone(), id.clone())).collect()
    }

    /// Every credit made, whose and how much.
    pub fn credited(&self) -> Vec<Credited> {
        lock(&self.0).credits.iter().map(|(credited, _)| credited.clone()).collect()
    }
}
