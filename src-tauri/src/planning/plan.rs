//! Everything that was entered or imported, in memory. All calculations work on this.

use super::{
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
    pub fn account(&self, id: i32) -> Option<&Row<Account>> {
        self.accounts.iter().find(|account| account.id == id)
    }

    pub fn account_named(&self, name: &str) -> Option<&Row<Account>> {
        self.accounts.iter().find(|account| same_name(&account.name, name))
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
