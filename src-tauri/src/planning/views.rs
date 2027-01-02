//! Results of the planning tools: what the agent reads and what the app shows.
//!
//! Every amount is rounded on its own from unrounded figures, so a sum can differ from its rounded parts by a cent. The
//! one exception is the breakdown, whose rows add up exactly.

use serde::Serialize;
use serde_with::skip_serializing_none;
use typeshare::typeshare;

use super::{
    inputs::{
        BreakdownBy,
        Direction,
    },
    model::*,
    types::*,
};

/// A labelled part of a whole.
#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Slice {
    pub label: String,
    pub amount: Money,
    pub share: Option<f64>,
}

// --- budget ------------------------------------------------------------------------------------------------------------

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BudgetLine {
    pub id: i32,
    pub item: BudgetItem,
    /// My share per month: amount / interval / people
    pub monthly_share: Money,
    /// Per month before splitting
    pub monthly_total: Money,
    /// My share per year
    pub yearly_share: Money,
    /// From the due date entered, or else from the transactions
    pub next_due: Option<Day>,
    /// What the transactions say about the item. It is not part of the plan and not stored
    pub booked: Option<Booked>,
}

/// Transactions found for a budget item, and what follows from them.
#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Booked {
    /// As the bank names it
    pub payee: String,
    pub account: String,
    pub matched_by: MatchedBy,
    /// The due date that is used, because none is entered
    pub due_date: Option<Day>,
    /// A bill every 6 or 12 months that was booked only once. The next one can come weeks earlier, because the first bill of
    /// a contract is often late.
    pub due_is_rough: bool,
    /// Split costs: what the transactions show, because it is not entered
    pub debit: Option<Debit>,
    /// Split costs: how many days after the due date the others paid the last time, because it is not entered
    pub others_pay_days_after: Option<i32>,
    /// Last transaction
    pub last: Day,
    /// Its amount, without sign
    pub amount: Money,
    /// The amount is different most of the time
    pub varies: bool,
    /// Amount before the last price change
    pub amount_before: Option<Money>,
    /// First transaction with the amount of today
    pub changed_on: Option<Day>,
    /// What the plan expects on the account, if something else is booked
    pub planned_amount: Option<Money>,
    /// It was expected on this day and did not come
    pub missing_since: Option<Day>,
    /// It did not come several times
    pub ended: bool,
    /// Ids of the transactions, newest first, at most 24
    pub transactions: Vec<i32>,
}

/// Expenses of one cost type, essential or extra.
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BudgetSection {
    pub title: String,
    pub cost_type: CostType,
    pub essential: bool,
    /// My share per month
    pub total: Money,
    pub lines: Vec<BudgetLine>,
}

/// Per month, my share.
#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct BudgetTotals {
    pub income: Money,
    pub expenses: Money,
    pub saving: Money,
    /// Income not planned yet; negative: the plan does not work out
    pub left: Money,
    pub saving_rate: Option<f64>,
    pub saving_rate_target: Option<f64>,
    /// Part of the expenses that is not essential
    pub optional_expenses: Money,
    /// Part of the expenses that is not paid monthly and has to be put aside
    pub yearly_reserve: Money,
    /// What the emergency fund has to cover per month
    pub emergency_need: Money,
}

/// An item that starts or ends after the shown month.
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BudgetChange {
    pub id: i32,
    pub name: String,
    pub date: Day,
    /// true: applies from this date; false: this is its last day
    pub starts: bool,
    pub monthly_share: Money,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BudgetView {
    pub month: Month,
    pub totals: BudgetTotals,
    pub income: Vec<BudgetLine>,
    /// In the order fixed, security, variable; each essential first, then extra. Empty sections are left out.
    pub expenses: Vec<BudgetSection>,
    pub savings: Vec<BudgetLine>,
    pub paid_by_others: Vec<BudgetLine>,
    /// Expenses by area of life, largest first
    pub by_area: Vec<Slice>,
    pub by_cost_type: Vec<Slice>,
    pub upcoming_changes: Vec<BudgetChange>,
}

// --- transfers ---------------------------------------------------------------------------------------------------------

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct PotTransfer {
    /// Missing: items without a pot, they stay on the main account
    pub pot: Option<String>,
    pub account: Option<String>,
    /// Transfer on payday
    pub monthly: Money,
    /// Income that arrives in the pot itself, e.g. a card the employer tops up. The transfer is that much smaller
    pub arrives_directly: Option<Money>,
    pub balance: Option<Money>,
    pub balance_date: Option<Day>,
    pub cap: Option<Money>,
    /// Balance as a share of the cap
    pub filled: Option<f64>,
    pub months_until_full: Option<i32>,
    /// Portfolio that would pay this pot forever at the withdrawal rate
    pub capital_needed: Money,
    /// Share of that capital the portfolio already has, at most 1
    pub covered_by_portfolio: Option<f64>,
    pub items: Vec<Slice>,
    /// Note on the pot, and what to know about its balance, e.g. that the cap is reached
    pub note: Option<String>,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TransferGroup {
    /// Name of the group, or of the pot if it is not in a group
    pub name: String,
    pub total: Money,
    pub pots: Vec<PotTransfer>,
}

/// What goes from the main account to which pot every month.
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TransfersView {
    pub month: Month,
    /// All transfers, without what stays on the main account
    pub total: Money,
    /// Expenses and savings without a pot
    pub stays_on_main_account: Money,
    pub withdrawal_rate: f64,
    pub portfolio: Money,
    pub groups: Vec<TransferGroup>,
}

// --- yearly costs ------------------------------------------------------------------------------------------------------

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct YearlyCost {
    pub id: i32,
    pub name: String,
    pub area: String,
    /// Full bill
    pub amount: Money,
    pub interval_months: i32,
    pub split_by: f64,
    pub my_yearly_share: Money,
    /// To put aside per month
    pub monthly_reserve: Money,
    /// 1 = January; empty if the due date is unknown
    pub due_months: Vec<i32>,
    pub next_due: Option<Day>,
    /// The due date is not entered, it comes from the transactions
    pub due_from_transactions: bool,
    pub pot: Option<String>,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CalendarMonth {
    /// 1 = January
    pub month: i32,
    /// My share
    pub total: Money,
    pub bills: Vec<Slice>,
}

/// Everything that is not paid monthly.
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct YearlyCostsView {
    pub month: Month,
    /// Real bills: fixed costs and security
    pub bills: Vec<YearlyCost>,
    /// Variable costs planned as a yearly sum, e.g. fuel or repairs
    pub budgets: Vec<YearlyCost>,
    pub yearly_total: Money,
    pub monthly_reserve: Money,
    pub monthly_reserve_bills: Money,
    pub by_area: Vec<Slice>,
    pub calendar: Vec<CalendarMonth>,
    pub due_date_unknown: Vec<String>,
}

// --- reserve -----------------------------------------------------------------------------------------------------------

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ReserveItem {
    pub id: i32,
    pub name: String,
    /// What has to be there today for this item
    pub target: Money,
    /// The due date that decides the target, moved to the next bank working day. In the past: the bill is late, but not
    /// booked yet
    pub due: Day,
    /// The due date is not entered, it comes from the transactions
    pub due_from_transactions: bool,
    /// All bills from today up to and including that date
    pub outflow: Money,
    /// What the next refill brings for this item
    pub monthly_share: Money,
    /// Refills that still come in time
    pub refills_before_due: i32,
    /// What the others pay before that due date
    pub paid_by_others_before: Money,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ReserveGap {
    /// Missing: a general setting
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<i32>,
    pub name: String,
    pub problem: String,
}

/// How much has to be on the account for bills right now.
#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ReserveView {
    pub date: Day,
    pub account: Option<String>,
    pub pots: Vec<String>,
    pub next_refill: Option<Day>,
    /// Only if nothing is missing; never a guess
    pub target: Option<Money>,
    /// Sum of the items that can be worked out: it has to be at least this much
    pub at_least: Money,
    pub missing: Vec<ReserveGap>,
    pub balance: Option<Money>,
    pub balance_date: Option<Day>,
    /// Balance minus target (or minus at_least if the target is unknown)
    pub difference: Option<Money>,
    pub items: Vec<ReserveItem>,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct UpcomingPayment {
    pub id: i32,
    pub name: String,
    /// Banks book on the next working day
    pub date: Day,
    /// The due date is not entered, it comes from the transactions
    pub due_from_transactions: bool,
    /// What leaves my account
    pub amount: Money,
}

// --- transactions ------------------------------------------------------------------------------------------------------

/// Sums of transactions in euros.
#[typeshare]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct BookingTotals {
    /// Also those in other currencies
    pub count: i32,
    pub money_in: Money,
    /// Without sign
    pub money_out: Money,
    /// In minus out
    pub net: Money,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CurrencyTotal {
    pub currency: String,
    /// In this currency
    pub money_in: Money,
    pub money_out: Money,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TransactionEntry {
    pub id: i32,
    pub date: Day,
    pub account: String,
    /// Negative: money left the account. In `currency`
    pub amount: Money,
    pub currency: String,
    pub counterparty: Option<String>,
    /// Only with show_ibans
    pub iban: Option<String>,
    pub text: String,
    /// Only with show_ibans
    pub mandate_reference: Option<String>,
    /// Between two of my accounts: neither income nor spending
    pub own_transfer: bool,
    pub other_account: Option<String>,
    /// Name of the budget item it belongs to
    pub budget_item: Option<String>,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TransactionGroup {
    /// Month as YYYY-MM, counterparty, or budget item
    pub label: String,
    pub total: BookingTotals,
}

/// First and last day with transactions of an account. Nothing is known about the days outside.
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AccountBookings {
    pub account: String,
    pub first: Day,
    pub last: Day,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TransactionsView {
    /// All that match, not only those listed
    pub total: BookingTotals,
    /// Not in the total, because amounts are not converted
    pub other_currencies: Vec<CurrencyTotal>,
    /// Transfers between my own accounts that match and are neither listed nor in the total
    pub own_transfers_left_out: Option<BookingTotals>,
    pub groups: Vec<TransactionGroup>,
    /// Groups that are not shown: all but the newest 100 months, or all but the 100 largest groups of another kind
    pub more_groups: i32,
    /// Newest first
    pub transactions: Vec<TransactionEntry>,
    pub known_days: Vec<AccountBookings>,
}

// --- recurring payments ------------------------------------------------------------------------------------------------

/// A payment that comes back, found in the transactions.
#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RecurringPayment {
    pub payee: String,
    pub account: String,
    pub direction: Direction,
    /// 1 = monthly, 3 = quarterly, 12 = yearly
    pub interval_months: i32,
    /// Day of the month on which it is due, 31 = the last one. Banks book on a working day
    pub day: i32,
    pub currency: String,
    /// Last amount, without sign
    pub amount: Money,
    /// The amount is different most of the time
    pub varies: bool,
    /// What to expect next: the last amount, or the average of a year if it varies
    pub usual_amount: Money,
    pub amount_before: Option<Money>,
    /// First transaction after the last price change
    pub changed_on: Option<Day>,
    pub per_month: Money,
    pub per_year: Money,
    pub first: Day,
    pub last: Day,
    pub count: i32,
    pub status: StreamStatus,
    pub next_expected: Option<Day>,
    /// It was expected on this day and did not come
    pub missing_since: Option<Day>,
    pub own_transfer: bool,
    pub other_account: Option<String>,
    pub budget_item: Option<BudgetItemMatch>,
    /// Items without transactions it could belong to
    pub possible_items: Vec<PossibleItem>,
    /// Ids of the transactions, newest first, at most 24
    pub transactions: Vec<i32>,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BudgetItemMatch {
    pub id: i32,
    pub name: String,
    pub matched_by: MatchedBy,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PossibleItem {
    pub id: i32,
    pub name: String,
    pub reason: String,
}

/// A budget item whose transactions are not known for certain.
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OpenItem {
    pub id: i32,
    pub name: String,
    /// As planned, before splitting
    pub amount: Money,
    pub interval_months: i32,
    pub problem: String,
    /// Best first. If one is right, set_budget_item with its payee makes the connection
    pub candidates: Vec<Candidate>,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Candidate {
    pub payee: String,
    pub account: String,
    pub amount: Money,
    /// Missing: booked only once so far
    pub interval_months: Option<i32>,
    pub last: Day,
    pub reason: String,
    pub transactions: Vec<i32>,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RecurringView {
    /// Booked last first
    pub payments: Vec<RecurringPayment>,
    /// Of the payments listed that did not end, in euros. Without own transfers, and without joint accounts unless one is
    /// asked for
    pub out_per_month: Money,
    pub in_per_month: Money,
    /// Items in force for which no transactions were found
    pub items_without_transactions: Vec<OpenItem>,
    /// A rhythm needs three transactions, or two that are half a year or a year apart. What was booked less often since the
    /// first day is not listed
    pub known_days: Vec<AccountBookings>,
}

// --- until payday ------------------------------------------------------------------------------------------------------

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ExpectedPayment {
    pub date: Day,
    /// Negative: leaves the account
    pub amount: Money,
    pub payee: String,
    pub budget_item: Option<String>,
    /// My own account it goes to or comes from
    pub other_account: Option<String>,
    /// The amount varies, this is the average
    pub varies: bool,
    /// Was expected on that day, but is not booked yet
    pub late: bool,
}

/// What is left until the next salary.
#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct UntilPaydayView {
    pub today: Day,
    pub account: Option<String>,
    pub balance: Option<Money>,
    pub balance_date: Option<Day>,
    pub payday: Option<Day>,
    /// Income that decides the payday
    pub income: Option<String>,
    /// Without what comes on payday
    pub expected: Vec<ExpectedPayment>,
    pub still_out: Money,
    pub still_in: Money,
    /// Balance after all that. Nothing is set aside for what does not come back regularly, such as food
    pub available: Option<Money>,
    pub days: Option<i32>,
    pub per_day: Option<Money>,
    /// What is missing for the answer or makes it uncertain: say so
    pub missing: Vec<String>,
}

// --- wealth ------------------------------------------------------------------------------------------------------------

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AccountView {
    pub id: i32,
    pub name: String,
    pub kind: AccountKind,
    pub institution: Option<String>,
    pub balance: Option<Money>,
    pub balance_date: Option<Day>,
    pub balance_source: Option<String>,
    pub emergency_fund: bool,
    pub shared: bool,
    pub hidden: bool,
    /// Empty for more than 35 days
    pub closed: bool,
    pub interest_rate: Option<f64>,
    pub monthly_payment: Option<Money>,
    pub payment_from: Option<Day>,
    pub note: Option<String>,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AssetView {
    pub id: i32,
    pub name: String,
    pub group: String,
    pub value: Money,
    pub yearly_loss_rate: f64,
    pub yearly_loss: Money,
    pub as_of: Day,
    pub note: Option<String>,
}

/// A figure with a limit, e.g. cars as a share of net worth.
#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Ratio {
    pub label: String,
    pub amount: Money,
    pub share: Option<f64>,
    pub limit: Option<f64>,
    /// Missing if there is no limit or nothing to compare with
    pub ok: Option<bool>,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CoverageStep {
    pub months: i32,
    pub amount: Money,
    /// At most 1
    pub filled: f64,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct EmergencyFundView {
    pub amount: Money,
    /// Costs that go on without income
    pub monthly_need: Money,
    pub months: Option<f64>,
    pub target_months: Option<f64>,
    pub target_amount: Option<Money>,
    /// Accounts and positions it consists of, largest first. Positions count at their latest value, also on earlier days.
    pub sources: Vec<Slice>,
    pub steps: Vec<CoverageStep>,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OutdatedBalance {
    pub account_id: i32,
    pub name: String,
    pub balance_date: Day,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WealthPoint {
    pub month: Month,
    /// Net worth without cars, tech and furniture: what they were worth in the past is not known
    pub without_assets: Money,
    pub portfolio: Money,
    /// Positive
    pub debts: Money,
    /// The balance of some accounts is not known for this month, see unknown_before
    pub incomplete: bool,
}

/// The first day on which the balance of an account is known.
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AccountStart {
    pub account_id: i32,
    pub name: String,
    pub from: Day,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WealthView {
    pub date: Day,
    pub net_worth: Money,
    /// Depots and crypto
    pub portfolio: Money,
    /// Checking, savings, money market, P2P and cash
    pub liquid: Money,
    pub other: Money,
    /// Positive
    pub debts: Money,
    /// Cars, tech, furniture at the value that was entered, see as_of in asset_list
    pub assets: Money,
    /// Joint accounts, not part of net worth
    pub shared: Money,
    pub accounts: Vec<AccountView>,
    pub asset_list: Vec<AssetView>,
    pub yearly_loss: Money,
    pub ratios: Vec<Ratio>,
    pub emergency_fund: EmergencyFundView,
    pub without_balance: Vec<String>,
    /// Balances older than 35 days
    pub outdated: Vec<OutdatedBalance>,
    /// Every month end since the first balance or booking, oldest first
    pub history: Vec<WealthPoint>,
    /// Accounts that are missing in the history before a day, the latest first
    pub unknown_before: Vec<AccountStart>,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LoanPoint {
    pub month: Month,
    pub remaining: Money,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LoanView {
    pub account_id: i32,
    pub name: String,
    pub institution: Option<String>,
    /// Joint loan: shown, but not part of the total
    pub shared: bool,
    /// Positive
    pub remaining: Option<Money>,
    pub balance_date: Option<Day>,
    pub interest_rate: Option<f64>,
    pub monthly_payment: Option<Money>,
    pub payment_from: Option<Day>,
    /// Missing if there is no payment, or if it never pays off the loan
    pub months_left: Option<i32>,
    pub paid_off: Option<Month>,
    pub interest_until_end: Option<Money>,
    /// Remaining debt at the end of every year until it is paid off
    pub schedule: Vec<LoanPoint>,
    pub note: Option<String>,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LoansView {
    /// Without joint loans, like the debts in net worth
    pub total: Money,
    pub loans: Vec<LoanView>,
}

// --- goals -------------------------------------------------------------------------------------------------------------

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GoalView {
    pub id: i32,
    pub goal: Goal,
    /// Same unit as the target: euros or months
    pub current: Option<f64>,
    /// Between 0 and 1
    pub progress: Option<f64>,
    pub reached: bool,
    /// Savings goals with a due date: what is missing per month until then
    pub monthly_needed: Option<Money>,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FirePoint {
    pub years: i32,
    pub year: i32,
    pub portfolio: Money,
    pub yearly_withdrawal: Money,
    /// If everything left in the budget were saved, too
    pub portfolio_if_rest_saved: Money,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CoastAge {
    pub age: i32,
    /// Enough today to reach the target at this age without saving any more
    pub needed_today: Money,
    /// At most 1
    pub progress: f64,
}

/// How far the portfolio is from paying for the plan. All figures in today's money.
#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FireView {
    pub portfolio: Money,
    pub yearly_expenses: Money,
    pub monthly_saving: Money,
    pub withdrawal_rate: f64,
    pub real_return: f64,
    /// Portfolio that pays the yearly expenses at the withdrawal rate
    pub fire_number: Money,
    /// The same if capital gains tax is due on everything withdrawn
    pub fire_number_with_tax: Money,
    pub progress: Option<f64>,
    /// Missing if it takes more than 60 years, or if the plan has no expenses
    pub years_left: Option<i32>,
    pub fire_year: Option<i32>,
    pub projection: Vec<FirePoint>,
    pub age: Option<i32>,
    pub coast_target: Option<Money>,
    pub coast: Vec<CoastAge>,
    /// Settings needed for the figures that are missing
    pub missing_settings: Vec<String>,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GoalsView {
    pub steps: Vec<GoalView>,
    pub yearly: Vec<GoalView>,
    pub milestones: Vec<GoalView>,
    pub rules: Vec<String>,
    pub fire: FireView,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ForecastTarget {
    pub label: String,
    pub metric: Metric,
    pub target: Money,
    /// Missing if not reached within 60 years; the current month if already reached
    pub reached: Option<Month>,
    /// The same with the savings in the budget
    pub reached_as_planned: Option<Month>,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ForecastPoint {
    pub month: Month,
    pub portfolio: Money,
    pub net_worth: Money,
    pub portfolio_as_planned: Money,
}

/// What happens if I save this much every month? All savings are assumed to be invested in the portfolio, also those the
/// budget puts elsewhere. Liquid money stays as it is, loans are paid back as agreed, assets lose value at their rate.
#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ForecastView {
    pub monthly_saving: Money,
    pub planned_monthly_saving: Money,
    pub saving_rate: Option<f64>,
    /// Left in the budget after saving this much; negative: too much
    pub left: Money,
    pub real_return: f64,
    pub targets: Vec<ForecastTarget>,
    /// The start, then one point per year end
    pub points: Vec<ForecastPoint>,
}

// --- portfolio ---------------------------------------------------------------------------------------------------------

/// Where the money in a breakdown row comes from.
#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BreakdownSource {
    /// Fund, or the security itself if held directly
    pub name: String,
    pub isin: Option<String>,
    pub direct: bool,
    pub amount: Money,
    /// Weight inside the fund
    pub weight: Option<f64>,
    /// What the fund calls the company, if not like the row, e.g. one of several share classes
    pub listed_as: Option<String>,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BreakdownRow {
    pub name: String,
    pub isin: Option<String>,
    pub ticker: Option<String>,
    pub country: Option<String>,
    pub sector: Option<String>,
    /// Exact to the cent: all rows add up to the total
    pub amount: Money,
    pub share: f64,
    /// Part of a fund whose holdings are not known
    pub unresolved: bool,
    /// Largest first
    pub sources: Vec<BreakdownSource>,
}

/// How well a fund could be broken down.
#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FundCoverage {
    pub name: String,
    pub isin: Option<String>,
    pub value: Money,
    pub holdings: i32,
    /// Share of the fund that the imported holdings explain
    pub covered: f64,
    pub unresolved: Money,
    pub holdings_as_of: Option<Day>,
    pub holdings_source: Option<String>,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BreakdownView {
    pub by: BreakdownBy,
    pub total: Money,
    /// Part of the total that sits in fund holdings nobody imported
    pub unresolved: Money,
    /// Rows before search and limit
    pub row_count: i32,
    /// Rows the search finds, before the limit. Without a search all rows
    pub found_count: i32,
    /// Sum of the rows the search finds, before the limit. Without a search the total
    pub found_total: Money,
    pub rows: Vec<BreakdownRow>,
    /// Sum of the rows cut off by the limit
    pub rest: Money,
    pub funds: Vec<FundCoverage>,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PositionView {
    pub id: i32,
    pub account: String,
    pub name: String,
    pub isin: Option<String>,
    pub kind: SecurityKind,
    pub quantity: Option<f64>,
    pub value: Money,
    pub share: f64,
    pub as_of: Day,
    pub emergency_fund: bool,
    pub holdings_as_of: Option<Day>,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PositionsView {
    pub total: Money,
    pub by_kind: Vec<Slice>,
    pub by_account: Vec<Slice>,
    /// Largest first
    pub positions: Vec<PositionView>,
}

// --- taxes -------------------------------------------------------------------------------------------------------------

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TaxAllowanceLine {
    pub id: i32,
    pub allowance: TaxAllowance,
    /// Granted minus used, never negative
    pub left: Money,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TaxesView {
    pub year: i32,
    /// Years with entries
    pub years: Vec<i32>,
    /// Saver's allowance for the whole year
    pub limit: Money,
    pub granted: Money,
    /// All capital income that uses up the allowance, also at banks without a granted one
    pub used: Money,
    /// Limit minus used, never negative
    pub left: Money,
    pub lines: Vec<TaxAllowanceLine>,
}

// --- overview ----------------------------------------------------------------------------------------------------------

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Hint {
    /// true: needs attention; false: good to know
    pub warning: bool,
    pub text: String,
    /// Page of the app that shows more: budget, portfolio, wealth, goals, transactions
    pub page: String,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OverviewView {
    pub month: Month,
    /// false: nothing planned yet, import or enter a plan first
    pub has_plan: bool,
    pub totals: BudgetTotals,
    pub by_area: Vec<Slice>,
    pub net_worth: Money,
    pub portfolio: Money,
    pub liquid: Money,
    pub debts: Money,
    pub assets: Money,
    /// Accounts that are none of the above. Net worth = liquid + portfolio + assets + other - debts
    pub other: Money,
    /// The last 24 month ends. The wealth tool knows all
    pub history: Vec<WealthPoint>,
    pub emergency_fund: EmergencyFundView,
    pub reserve: ReserveView,
    /// Bills within the next 60 days
    pub upcoming_payments: Vec<UpcomingPayment>,
    pub next_goal: Option<GoalView>,
    pub taxes: TaxesView,
    pub shared_accounts: Vec<AccountView>,
    pub evaluations: Vec<Evaluation>,
    pub hints: Vec<Hint>,
}

// --- entries as stored ---------------------------------------------------------------------------------------------

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AccountsView {
    pub accounts: Vec<AccountView>,
}

// --- pots --------------------------------------------------------------------------------------------------------------

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PotEntry {
    pub id: i32,
    pub pot: Pot,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PotsView {
    pub pots: Vec<PotEntry>,
}

#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct EvaluationsView {
    pub evaluations: Vec<Evaluation>,
}
