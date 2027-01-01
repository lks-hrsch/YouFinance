//! Everything that was entered or imported, in memory. All calculations work on this.

use std::cell::OnceCell;

use super::{
    bookings::Booking,
    matching::{
        self,
        Found,
    },
    model::*,
    types::*,
};

#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// Injected so that calculations can be tested for any day
    pub today: Day,
    /// In display order
    pub items: Vec<Row<BudgetItem>>,
    pub pots: Vec<Row<Pot>>,
    /// Without hidden accounts
    pub accounts: Vec<Row<Account>>,
    pub securities: Vec<Row<Security>>,
    /// Without positions of hidden accounts
    pub positions: Vec<Row<Position>>,
    pub holdings: Vec<FundHolding>,
    pub assets: Vec<Row<Asset>>,
    pub goals: Vec<Row<Goal>>,
    pub tax_allowances: Vec<Row<TaxAllowance>>,
    pub evaluations: Vec<Evaluation>,
    pub settings: Settings,
    /// Oldest first, without those of hidden accounts
    pub bookings: Vec<Booking>,
    /// See [`Plan::found`]
    pub found: OnceCell<Found>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Position {
    pub account_id: i32,
    pub security_id: i32,
    pub quantity: Option<f64>,
    pub value: Money,
    pub as_of: Day,
    pub emergency_fund: bool,
}

/// A holding and the fund it belongs to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FundHolding {
    pub security_id: i32,
    pub holding: Holding,
}

impl Plan {
    /// What the bookings say about the plan. Worked out when it is asked for, not entered: it must never be stored or
    /// exported.
    pub fn found(&self) -> &Found {
        self.found.get_or_init(|| matching::find(self))
    }

    pub fn account(&self, id: i32) -> Option<&Row<Account>> {
        self.accounts.iter().find(|account| account.id == id)
    }

    pub fn account_named(&self, name: &str) -> Option<&Row<Account>> {
        self.accounts.iter().find(|account| same_name(&account.name, name))
    }

    /// An account by name or id.
    pub fn account_called(&self, called: &NameOrId) -> Result<&Row<Account>, String> {
        let named: Vec<_> = self.accounts.iter().filter(|account| same_name(&account.name, &called.0)).collect();
        match named[..] {
            [account] => Ok(account),
            [] => called.0.trim().parse().ok().and_then(|id| self.account(id)).ok_or_else(|| {
                let known: Vec<_> = self.accounts.iter().map(|account| account.name.as_str()).collect();
                format!("there is no account '{called}', only {}", known.join(", "))
            }),
            _ => Err(format!("there are several accounts named '{called}', give the id")),
        }
    }

    pub fn item(&self, id: i32) -> Option<&Row<BudgetItem>> {
        self.items.iter().find(|item| item.id == id)
    }

    pub fn security(&self, id: i32) -> Option<&Row<Security>> {
        self.securities.iter().find(|security| security.id == id)
    }

    pub fn pot(&self, name: &str) -> Option<&Row<Pot>> {
        self.pots.iter().find(|pot| same_name(&pot.name, name))
    }
}

/// Names are compared without regard to case and surrounding space.
pub fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}
