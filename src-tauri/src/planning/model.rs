//! What the user enters. Each struct is a database row, an entry of the plan file and the input of a tool at once, so
//! these three cannot drift apart.

use std::ops::Deref;

use diesel::{
    prelude::*,
    sqlite::Sqlite,
};
use schemars::JsonSchema;
use serde::{
    Deserialize,
    Serialize,
};
use serde_with::skip_serializing_none;
use typeshare::typeshare;

use super::{
    names::payee_rules,
    types::*,
};
use crate::schema::*;

/// An entry with its database id.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row<T> {
    pub id: i32,
    pub data: T,
}

impl<T> Deref for Row<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.data
    }
}

impl<T> From<(i32, T)> for Row<T> {
    fn from((id, data): (i32, T)) -> Self {
        Row { id, data }
    }
}

fn yes() -> bool {
    true
}

fn one() -> i32 {
    1
}

fn undivided() -> f64 {
    1.0
}

fn general() -> String {
    "general".to_string()
}

fn manual() -> String {
    "manual".to_string()
}

/// One line of the budget.
#[skip_serializing_none]
#[typeshare]
#[derive(
    Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema, Queryable, Selectable, Insertable, AsChangeset,
)]
#[diesel(table_name = budget_items, check_for_backend(Sqlite), treat_none_as_null = true)]
#[serde(deny_unknown_fields)]
pub struct BudgetItem {
    pub name: String,
    pub kind: ItemKind,
    /// Area of life, e.g. housing, mobility, pets
    #[serde(default = "general")]
    pub area: String,
    /// Required for expenses
    pub cost_type: Option<CostType>,
    /// false: could be cut without changing the basics of life
    #[serde(default = "yes")]
    pub essential: bool,
    /// Full amount per interval, before splitting, always positive
    #[diesel(column_name = amount_minor)]
    pub amount: Money,
    /// 1 = monthly, 3 = quarterly, 12 = yearly
    #[serde(default = "one")]
    pub interval_months: i32,
    /// Any known due date; it repeats every interval. Leave it out if the payments can be seen in the transactions: then
    /// it comes from there
    pub due_date: Option<Day>,
    /// What identifies the transactions of this item if its name does not: the counterparty, its IBAN or words of the
    /// text. All words have to occur; a semicolon separates alternatives
    pub payee: Option<String>,
    /// Number of people sharing the costs; my share is the amount divided by it
    #[serde(default = "undivided")]
    pub split_by: f64,
    pub shared_with: Option<String>,
    /// Split costs: does the full amount leave my account or only my share?
    pub debit: Option<Debit>,
    /// Split costs debited in full: the others pay me back this many days after the due date
    pub others_pay_days_after: Option<i32>,
    /// Somebody else pays all of it: listed, but not part of my budget
    pub paid_by: Option<String>,
    /// Sub-account that receives my monthly share on payday. For income: where it arrives, if not on the main account
    pub pot: Option<String>,
    /// Costs that go on without income: the emergency fund has to cover them
    #[serde(default)]
    pub covered_by_emergency_fund: bool,
    /// First day this version applies
    pub valid_from: Option<Day>,
    /// Last day this version applies
    pub valid_to: Option<Day>,
    #[serde(default)]
    pub sort_order: i32,
    pub note: Option<String>,
}

impl Default for BudgetItem {
    fn default() -> Self {
        BudgetItem {
            name: String::new(),
            kind: ItemKind::Expense,
            area: general(),
            cost_type: None,
            essential: true,
            amount: Money::ZERO,
            interval_months: 1,
            due_date: None,
            payee: None,
            split_by: 1.0,
            shared_with: None,
            debit: None,
            others_pay_days_after: None,
            paid_by: None,
            pot: None,
            covered_by_emergency_fund: false,
            valid_from: None,
            valid_to: None,
            sort_order: 0,
            note: None,
        }
    }
}

impl BudgetItem {
    pub fn check(&self) -> Result<(), String> {
        let fail = |problem: &str| Err(format!("{}: {problem}", self.name));
        if self.name.trim().is_empty() {
            return Err("name is missing".to_string());
        }
        if self.area.trim().is_empty() {
            return fail("area is missing");
        }
        if self.kind == ItemKind::Expense && self.cost_type.is_none() {
            return fail("an expense needs cost_type: fixed, variable or security");
        }
        if self.amount < Money::ZERO {
            return fail("amount must not be negative, the kind decides the direction");
        }
        if self.interval_months < 1 {
            return fail("interval_months must be at least 1");
        }
        if !self.split_by.is_finite() || self.split_by < 1.0 {
            return fail("split_by must be at least 1");
        }
        if self.others_pay_days_after.is_some_and(|days| !(0..=366).contains(&days)) {
            return fail("others_pay_days_after must be between 0 and 366");
        }
        if self.payee.as_deref().is_some_and(|payee| payee_rules(payee).is_empty()) {
            return fail("payee has to contain a word, or be left out");
        }
        if matches!((self.valid_from, self.valid_to), (Some(from), Some(to)) if to < from) {
            return fail("valid_to is before valid_from");
        }
        Ok(())
    }
}

/// A sub-account that is filled every month, e.g. for repairs or the pet.
#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Pot {
    /// As used in the `pot` field of budget items
    pub name: String,
    /// Pots of one group get a common transfer
    pub group: Option<String>,
    /// Name of the account that holds the money
    pub account: Option<String>,
    /// Stop filling at this balance
    pub cap: Option<Money>,
    pub note: Option<String>,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Balance {
    pub date: Day,
    /// Debts are negative
    pub amount: Money,
    #[serde(default = "manual")]
    pub source: String,
}

/// Days after which a balance says little about today
pub const OUTDATED_AFTER_DAYS: i64 = 35;

/// An account with what planning needs to know about it. Connected accounts keep their name from the bank connection.
#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Account {
    pub name: String,
    #[serde(default)]
    pub kind: AccountKind,
    /// Bank or broker
    pub institution: Option<String>,
    /// Helps to recognise transfers between my own accounts
    pub iban: Option<String>,
    /// The balance belongs to the emergency fund
    #[serde(default)]
    pub emergency_fund: bool,
    /// Joint account: shown, but never counted as mine
    #[serde(default)]
    pub shared: bool,
    /// Left out everywhere, e.g. a duplicate
    #[serde(default)]
    pub hidden: bool,
    /// Per year, 0.02 = 2 %
    pub interest_rate: Option<f64>,
    /// Loans: what I pay back per month
    pub monthly_payment: Option<Money>,
    /// Loans: first payment
    pub payment_from: Option<Day>,
    pub note: Option<String>,
    /// Oldest first
    #[serde(default)]
    pub balances: Vec<Balance>,
}

impl Account {
    /// Latest balance known on a day.
    pub fn balance_on(&self, day: Day) -> Option<&Balance> {
        self.balances.iter().rev().find(|balance| balance.date <= day)
    }

    /// It is empty, and not only since yesterday.
    pub fn is_closed_on(&self, day: Day) -> bool {
        let outdated = day.add_days(-OUTDATED_AFTER_DAYS);
        self.balance_on(day).is_some_and(|balance| balance.amount == Money::ZERO && balance.date < outdated)
    }
}

/// Something that can be held in a depot.
#[skip_serializing_none]
#[derive(
    Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema, Queryable, Selectable, Insertable, AsChangeset,
)]
#[diesel(table_name = securities, check_for_backend(Sqlite))]
#[serde(deny_unknown_fields)]
pub struct Security {
    pub isin: Option<String>,
    pub name: String,
    #[serde(default)]
    pub kind: SecurityKind,
    pub country: Option<String>,
    pub sector: Option<String>,
    /// Funds: date of the imported holdings
    pub holdings_as_of: Option<Day>,
    /// Funds: where the holdings come from
    pub holdings_source: Option<String>,
}

/// One line of what a fund consists of.
#[skip_serializing_none]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema, Queryable, Selectable, Insertable)]
#[diesel(table_name = fund_holdings, check_for_backend(Sqlite))]
#[serde(deny_unknown_fields)]
pub struct Holding {
    pub isin: Option<String>,
    pub name: String,
    pub ticker: Option<String>,
    /// 0.05 = 5 %
    pub weight: f64,
    pub country: Option<String>,
    pub sector: Option<String>,
    /// Equity, Bond, Cash, Money market, Derivatives, Commodity, Crypto, Real estate, Other, or what the issuer calls it
    pub asset_class: Option<String>,
}

/// Something I own that loses value: car, tech, furniture.
#[skip_serializing_none]
#[typeshare]
#[derive(
    Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema, Queryable, Selectable, Insertable, AsChangeset,
)]
#[diesel(table_name = assets, check_for_backend(Sqlite), treat_none_as_null = true)]
#[serde(deny_unknown_fields)]
pub struct Asset {
    pub name: String,
    /// e.g. cars, tech, furniture; "cars" has a limit of its own
    #[diesel(column_name = group_name)]
    pub group: String,
    #[diesel(column_name = value_minor)]
    pub value: Money,
    /// 0.15 = loses 15 % per year
    #[serde(default)]
    pub yearly_loss_rate: f64,
    pub as_of: Day,
    pub note: Option<String>,
}

#[skip_serializing_none]
#[typeshare]
#[derive(
    Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema, Queryable, Selectable, Insertable, AsChangeset,
)]
#[diesel(table_name = goals, check_for_backend(Sqlite), treat_none_as_null = true)]
#[serde(deny_unknown_fields)]
pub struct Goal {
    #[serde(default)]
    pub kind: GoalKind,
    /// Order within its kind
    pub position: Option<i32>,
    pub text: String,
    /// Figure that decides whether the goal is reached; without one it is ticked off with reached_at
    pub metric: Option<Metric>,
    /// Euros, or months for emergency_fund_months
    pub target: Option<f64>,
    pub due_date: Option<Day>,
    pub reached_at: Option<Day>,
    pub note: Option<String>,
}

/// German saver's allowance (Freistellungsauftrag) at one bank.
#[skip_serializing_none]
#[typeshare]
#[derive(
    Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema, Queryable, Selectable, Insertable, AsChangeset,
)]
#[diesel(table_name = tax_allowances, check_for_backend(Sqlite), treat_none_as_null = true)]
#[serde(deny_unknown_fields)]
pub struct TaxAllowance {
    pub year: i32,
    pub institution: String,
    /// Empty: no allowance placed there, e.g. a foreign broker
    #[diesel(column_name = granted_minor)]
    pub granted: Option<Money>,
    /// Taxable income there that uses up the allowance
    #[diesel(column_name = used_minor)]
    pub used: Option<Money>,
    pub as_of: Option<Day>,
    pub note: Option<String>,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Figure {
    pub label: String,
    pub amount: Option<Money>,
    /// For anything that is not an amount, e.g. "3.1 %"
    pub text: Option<String>,
}

/// A result worked out elsewhere, e.g. by the agent, kept so that chat and app show the same figures.
#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Evaluation {
    /// Saving under the same key replaces the result
    pub key: String,
    pub title: String,
    /// The answer in a few words
    pub status: Option<String>,
    pub as_of: Day,
    pub period_from: Option<Day>,
    pub period_to: Option<Day>,
    #[serde(default)]
    pub figures: Vec<Figure>,
    pub note: Option<String>,
}

/// Assumptions and limits. Shares and rates are fractions: 0.04 = 4 %.
#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub birth_year: Option<i32>,
    /// Share of the portfolio that can be spent per year
    pub withdrawal_rate: f64,
    /// Yearly return after inflation
    pub real_return: f64,
    /// Capital gains tax including solidarity surcharge
    pub capital_gains_tax: f64,
    /// Portfolio wanted at retirement, in today's money
    pub coast_target: Option<Money>,
    /// Retirement ages to compare
    pub coast_ages: Vec<i32>,
    /// Share of net income to save
    pub saving_rate_target: Option<f64>,
    /// Months of basic costs the emergency fund should cover
    pub emergency_fund_target_months: Option<f64>,
    /// Limit for things that lose value, as a share of net worth
    pub consumer_goods_max_share: Option<f64>,
    /// Limit for cars, as a share of net worth
    pub cars_max_share: Option<f64>,
    /// Limit for the yearly loss of value, as a share of yearly net income
    pub yearly_loss_max_share: Option<f64>,
    /// Saver's allowance per year
    pub tax_allowance_limit: Money,
    /// Account the yearly bills are paid from
    pub reserve_account: Option<String>,
    /// Pots that live on that account
    pub reserve_pots: Vec<String>,
    /// Day of the month on which the pots are filled
    pub refill_day: Option<i32>,
    /// My own rules, in my own words
    pub rules: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            birth_year: None,
            withdrawal_rate: 0.04,
            real_return: 0.05,
            capital_gains_tax: 0.26375,
            coast_target: None,
            coast_ages: vec![50, 55, 60, 65],
            saving_rate_target: None,
            emergency_fund_target_months: None,
            consumer_goods_max_share: None,
            cars_max_share: None,
            yearly_loss_max_share: None,
            tax_allowance_limit: Money(100_000),
            reserve_account: None,
            reserve_pots: Vec::new(),
            refill_day: None,
            rules: Vec::new(),
        }
    }
}

impl Settings {
    pub fn check(&self) -> Result<(), String> {
        if !(self.withdrawal_rate > 0.0 && self.withdrawal_rate <= 1.0) {
            return Err("withdrawal_rate must be a fraction above 0, e.g. 0.04".to_string());
        }
        if !(self.real_return > -1.0 && self.real_return <= 1.0) {
            return Err("real_return must be a fraction, e.g. 0.05".to_string());
        }
        if !(0.0..1.0).contains(&self.capital_gains_tax) {
            return Err("capital_gains_tax must be a fraction below 1".to_string());
        }
        if self.refill_day.is_some_and(|day| !(1..=31).contains(&day)) {
            return Err("refill_day must be between 1 and 31".to_string());
        }
        Ok(())
    }
}
