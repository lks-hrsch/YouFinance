//! Arguments of the tools. The JSON schemas the agent sees come from these types and their comments.

use schemars::JsonSchema;
use serde::{
    Deserialize,
    Serialize,
};
use serde_with::skip_serializing_none;
use typeshare::typeshare;

use super::types::*;

#[typeshare]
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct NoInput {}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct MonthInput {
    /// Default: the current month
    pub month: Option<Month>,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct DayInput {
    /// Default: today
    pub date: Option<Day>,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct YearInput {
    /// Default: the current year, or the latest one with entries
    pub year: Option<i32>,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ForecastInput {
    /// Default: the savings in the budget. All of it is assumed to be invested in the portfolio
    pub monthly_saving: Option<Money>,
    /// Yearly return after inflation, 0.05 = 5 %. Default: the setting
    pub real_return: Option<f64>,
    /// An amount to reach, in addition to the milestones
    pub target: Option<Money>,
}

#[typeshare]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BreakdownBy {
    /// Single companies, with everything held through funds
    #[default]
    Company,
    /// Funds and securities as bought
    Fund,
    Country,
    Sector,
    AssetClass,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct BreakdownInput {
    pub by: BreakdownBy,
    /// Only this account
    pub account: Option<String>,
    /// Only rows whose name, ISIN or ticker contains this text
    pub search: Option<String>,
    /// Largest rows to return, default 50, at most 5000
    pub limit: Option<i32>,
}

#[typeshare]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChartKind {
    /// Expenses by area
    Expenses,
    /// Income, expenses, savings and what is left
    Budget,
    /// Net worth over time
    NetWorth,
    /// Portfolio from now on, as planned and with another savings rate
    Forecast,
    /// Largest companies, or countries, sectors, asset classes
    Breakdown,
    /// Months covered by the emergency fund
    EmergencyFund,
    /// Progress of the milestones
    Goals,
    /// Bills by month
    YearlyCosts,
    /// What was really paid in each of the last twelve months, from the transactions
    Spending,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChartInput {
    pub kind: ChartKind,
    /// Month of the budget charts; spending: the last month
    pub month: Option<Month>,
    /// breakdown: what to group by
    #[serde(default)]
    pub by: BreakdownBy,
    /// forecast: savings to compare with the plan
    pub monthly_saving: Option<Money>,
}

#[typeshare]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    BudgetItem,
    Pot,
    Position,
    Asset,
    Goal,
    TaxAllowance,
    /// A balance that was entered by hand; needs the date
    Balance,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteInput {
    pub kind: EntryKind,
    /// For a balance: the id of its account
    pub id: i32,
    /// Only for a balance: its day
    pub date: Option<Day>,
}

/// The entry that was written.
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Saved {
    pub id: i32,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetBalanceInput {
    /// Name of the account
    pub account: String,
    /// Debts are negative
    pub amount: Money,
    /// Default: today
    pub date: Option<Day>,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetPositionInput {
    /// Name of the depot account
    pub account: String,
    pub isin: Option<String>,
    /// Required for a security that is not known yet
    pub name: Option<String>,
    pub kind: Option<SecurityKind>,
    pub quantity: Option<f64>,
    pub value: Money,
    /// Default: today
    pub as_of: Option<Day>,
    /// Counts for the emergency fund, e.g. a money market fund
    pub emergency_fund: Option<bool>,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ImportPlanInput {
    /// Path of a plan file on this computer
    pub path: Option<String>,
    /// Or the plan itself
    #[typeshare(serialized_as = "any")]
    pub plan: Option<serde_json::Value>,
    /// Only check the plan and say what would be imported
    pub dry_run: bool,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ExportPlanInput {
    /// Write the plan to this file instead of returning it. An existing file is not overwritten.
    pub path: Option<String>,
    /// Include the holdings of all funds
    pub with_holdings: bool,
    /// Include the IBANs of the accounts. Importing a plan without them keeps those that are known
    pub with_ibans: bool,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ImportHoldingsInput {
    /// Fund the holdings belong to
    pub isin: String,
    /// Path of the issuer's file on this computer: CSV, TSV, XLSX or the XML file iShares calls .xls
    pub path: Option<String>,
    /// Or the file itself, base64 encoded
    pub content_base64: Option<String>,
    /// Date of the holdings, if the file does not say
    pub as_of: Option<Day>,
    /// Where the holdings come from. Say so if they are those of another fund on the same index.
    pub source: Option<String>,
}

/// What an import wrote, or would write.
#[typeshare]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ImportSummary {
    pub dry_run: bool,
    pub imported: Vec<ImportCount>,
}

#[typeshare]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ImportCount {
    pub what: String,
    pub count: i32,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HoldingsSummary {
    pub fund: String,
    pub holdings: i32,
    /// 1 = the weights explain the whole fund
    pub total_weight: f64,
    pub with_isin: i32,
    pub as_of: Option<Day>,
    /// What looks odd, e.g. only the ten largest holdings
    pub warnings: Vec<String>,
}

// --- transactions ------------------------------------------------------------------------------------------------------

#[typeshare]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// Money that came in
    In,
    /// Money that was paid
    Out,
}

#[typeshare]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TransactionGroupBy {
    Month,
    /// Names of the same payee that differ a little are one group
    Counterparty,
    BudgetItem,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct TransactionsInput {
    /// Name or id of the account. Default: all except joint accounts
    pub account: Option<NameOrId>,
    /// First day
    pub from: Option<Day>,
    /// Last day
    pub to: Option<Day>,
    /// Only if counterparty or text contain this, in any case
    pub search: Option<String>,
    pub direction: Option<Direction>,
    /// Without sign, for both directions
    pub min_amount: Option<Money>,
    /// Without sign, for both directions
    pub max_amount: Option<Money>,
    /// Also transfers between my own accounts. They are neither income nor spending, so by default they are left out of the
    /// list and the sums, and only added up in own_transfers_left_out
    pub include_transfers: bool,
    /// Only the transactions that belong to this item of the budget, by name or id
    pub budget_item: Option<NameOrId>,
    /// Add up per month, counterparty or budget item. At most 100 groups are shown: the newest months, or the largest of
    /// the others. more_groups says how many are missing
    pub group_by: Option<TransactionGroupBy>,
    /// Newest transactions to list, default 50, at most 1000; with group_by the default is 0. The sums always cover all
    pub limit: Option<i32>,
    /// Show full IBANs
    pub show_ibans: bool,
}

/// One transaction to import.
#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewBooking {
    /// Booking day
    pub date: Day,
    /// Negative if money leaves the account
    pub amount: Money,
    /// Default: EUR
    pub currency: Option<String>,
    /// Who was paid, or who paid. For a card payment the shop, if it is known
    pub counterparty: Option<String>,
    pub counterparty_iban: Option<String>,
    /// Booking text and purpose
    pub text: Option<String>,
    pub mandate_reference: Option<String>,
    pub value_date: Option<Day>,
    /// Balance of the account after this transaction
    pub balance_after: Option<Money>,
    /// Whether this is a transfer between my own accounts. Leave it out if it is not known: then the other transactions
    /// decide
    pub own_transfer: Option<bool>,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportTransactionsInput {
    /// Name or id of the account. It has to exist, see set_account
    pub account: NameOrId,
    /// Path of a bank statement on this computer: CSV (German bank export with "IBAN Auftragskonto") or MT940
    pub path: Option<String>,
    /// Or the file itself, base64 encoded
    pub content_base64: Option<String>,
    /// Or the transactions themselves
    pub transactions: Option<Vec<NewBooking>>,
}

/// What an import of transactions did.
#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TransactionsSummary {
    pub account: String,
    pub read: i32,
    pub added: i32,
    /// Known before: same account, day, amount and currency, and the payee is the same or in doubt. See warnings for the
    /// doubtful ones
    pub already_there: i32,
    /// Known ones for which own_transfer was changed, or whose day or currency an older version had read wrongly from an
    /// MT940 file
    pub updated: i32,
    pub first: Option<Day>,
    pub last: Option<Day>,
    pub warnings: Vec<String>,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct RecurringInput {
    /// Name or id of the account. Default: all
    pub account: Option<NameOrId>,
    pub direction: Option<Direction>,
    /// Only if payee or budget item contain this
    pub search: Option<String>,
    /// Only what has no item in the budget yet, without interest on loans, which their instalment covers
    pub not_in_plan: bool,
    /// Also payments that stopped
    pub include_ended: bool,
}

#[skip_serializing_none]
#[typeshare]
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct UntilPaydayInput {
    /// Name or id of the account. Default: the one on which the salary arrives
    pub account: Option<NameOrId>,
}

/// A chart as an image, with its message in words.
#[typeshare]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ChartView {
    pub title: String,
    pub summary: String,
    pub png_base64: String,
}
