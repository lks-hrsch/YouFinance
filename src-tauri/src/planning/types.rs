//! Value types shared by database rows, tool input and tool output.

use std::{
    borrow::Cow,
    fmt,
    iter::Sum,
    ops::{
        Add,
        AddAssign,
        Neg,
        Sub,
    },
    str::FromStr,
};

use chrono::{
    Datelike,
    Days,
    Months,
    NaiveDate,
};
use diesel::{
    backend::Backend,
    deserialize::{
        self,
        FromSql,
        FromSqlRow,
    },
    expression::AsExpression,
    serialize::{
        self,
        IsNull,
        Output,
        ToSql,
    },
    sql_types::{
        BigInt,
        Text,
    },
    sqlite::Sqlite,
};
use schemars::{
    json_schema,
    JsonSchema,
    Schema,
    SchemaGenerator,
};
use serde::{
    de::Error,
    Deserialize,
    Deserializer,
    Serialize,
    Serializer,
};
use typeshare::typeshare;

/// An amount in euros with two decimals, e.g. 1234.56. Stored and added up as whole cents.
#[typeshare(serialized_as = "f64")]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, AsExpression, FromSqlRow)]
#[diesel(sql_type = BigInt)]
pub struct Money(pub i64);

impl Money {
    pub const ZERO: Money = Money(0);

    /// Round fractional cents, half away from zero.
    pub fn from_cents(cents: f64) -> Self {
        Money(cents.round() as i64)
    }

    pub fn from_euros(euros: f64) -> Self {
        Self::from_cents(euros * 100.0)
    }

    /// Whole cents as a float, for calculations that must not round in between.
    pub fn cents(self) -> f64 {
        self.0 as f64
    }

    /// Share of a whole; `None` if the whole is not positive.
    pub fn share_of(self, whole: Money) -> Option<f64> {
        (whole.0 > 0).then(|| round_share(self.cents() / whole.cents()))
    }
}

/// Six decimals are plenty for a share and keep tool output readable.
pub fn round_share(share: f64) -> f64 {
    (share * 1e6).round() / 1e6
}

impl fmt::Display for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let cents = self.0.unsigned_abs();
        write!(f, "{sign}{}.{:02}", cents / 100, cents % 100)
    }
}

impl Add for Money {
    type Output = Money;

    fn add(self, other: Money) -> Money {
        Money(self.0 + other.0)
    }
}

impl AddAssign for Money {
    fn add_assign(&mut self, other: Money) {
        self.0 += other.0;
    }
}

impl Sub for Money {
    type Output = Money;

    fn sub(self, other: Money) -> Money {
        Money(self.0 - other.0)
    }
}

impl Neg for Money {
    type Output = Money;

    fn neg(self) -> Money {
        Money(-self.0)
    }
}

impl Sum for Money {
    fn sum<I: Iterator<Item = Money>>(iter: I) -> Money {
        Money(iter.map(|money| money.0).sum())
    }
}

impl Serialize for Money {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_f64(self.cents() / 100.0)
    }
}

impl<'de> Deserialize<'de> for Money {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let euros = f64::deserialize(deserializer)?;
        if !euros.is_finite() || euros.abs() > 1e12 {
            return Err(D::Error::custom("amount out of range"));
        }
        Ok(Money::from_euros(euros))
    }
}

impl JsonSchema for Money {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "Money".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "number", "description": "Euros, e.g. 1234.56" })
    }
}

impl ToSql<BigInt, Sqlite> for Money {
    fn to_sql<'b>(&'b self, out: &mut Output<'b, '_, Sqlite>) -> serialize::Result {
        out.set_value(self.0);
        Ok(IsNull::No)
    }
}

impl FromSql<BigInt, Sqlite> for Money {
    fn from_sql(bytes: <Sqlite as Backend>::RawValue<'_>) -> deserialize::Result<Self> {
        <i64 as FromSql<BigInt, Sqlite>>::from_sql(bytes).map(Money)
    }
}

/// What an entry is called, or its id. A number is taken as well.
#[typeshare(serialized_as = "String")]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct NameOrId(pub String);

impl fmt::Display for NameOrId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0.trim())
    }
}

impl<'de> Deserialize<'de> for NameOrId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged, expecting = "expected a name or an id")]
        enum Given {
            Name(String),
            Id(i32),
        }
        Ok(match Given::deserialize(deserializer)? {
            Given::Name(name) => NameOrId(name),
            Given::Id(id) => NameOrId(id.to_string()),
        })
    }
}

impl JsonSchema for NameOrId {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "NameOrId".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": ["string", "integer"] })
    }
}

/// A date as YYYY-MM-DD.
#[typeshare(serialized_as = "String")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, AsExpression, FromSqlRow)]
#[diesel(sql_type = Text)]
pub struct Day(pub NaiveDate);

impl Day {
    pub fn today() -> Self {
        Day(chrono::Local::now().date_naive())
    }

    pub fn month(self) -> Month {
        Month(self.0.with_day(1).unwrap())
    }

    pub fn add_days(self, days: i64) -> Self {
        let span = Days::new(days.unsigned_abs());
        Day(if days < 0 { self.0 - span } else { self.0 + span })
    }

    /// Same day `months` later; the 31st becomes the last day of a shorter month.
    pub fn add_months(self, months: i32) -> Self {
        let span = Months::new(months.unsigned_abs());
        Day(if months < 0 { self.0 - span } else { self.0 + span })
    }
}

impl Default for Day {
    fn default() -> Self {
        Day(NaiveDate::from_ymd_opt(2000, 1, 1).unwrap())
    }
}

/// A calendar month as YYYY-MM. Holds the first day.
#[typeshare(serialized_as = "String")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Month(NaiveDate);

impl Month {
    pub fn first(self) -> Day {
        Day(self.0)
    }

    pub fn last(self) -> Day {
        self.add(1).first().add_days(-1)
    }

    pub fn add(self, months: i32) -> Self {
        Month(self.first().add_months(months).0)
    }

    pub fn year(self) -> i32 {
        self.0.year()
    }

    /// 1 = January
    pub fn number(self) -> i32 {
        self.0.month() as i32
    }

    /// The given day of this month, at most its last one.
    pub fn day(self, day: i32) -> Day {
        self.first().add_days(i64::from(day.max(1)) - 1).min(self.last())
    }
}

impl Default for Month {
    fn default() -> Self {
        Day::default().month()
    }
}

macro_rules! text_value {
    ($type:ident, $pattern:literal, $description:literal, $parse:expr, $format:literal) => {
        impl FromStr for $type {
            type Err = String;

            fn from_str(text: &str) -> Result<Self, String> {
                let parse: fn(&str) -> Option<NaiveDate> = $parse;
                parse(text)
                    .map($type)
                    .ok_or_else(|| format!("'{text}' is not {}", $description))
            }
        }

        impl fmt::Display for $type {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", self.0.format($format))
            }
        }

        impl Serialize for $type {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.collect_str(self)
            }
        }

        impl<'de> Deserialize<'de> for $type {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                String::deserialize(deserializer)?.parse().map_err(D::Error::custom)
            }
        }

        impl JsonSchema for $type {
            fn inline_schema() -> bool {
                true
            }

            fn schema_name() -> Cow<'static, str> {
                stringify!($type).into()
            }

            fn json_schema(_: &mut SchemaGenerator) -> Schema {
                json_schema!({ "type": "string", "pattern": $pattern, "description": $description })
            }
        }
    };
}

/// A digit for every 0, everything else as it is. chrono alone would take signs, blanks and years of any length.
fn has_shape(text: &str, shape: &str) -> bool {
    text.len() == shape.len()
        && text.bytes().zip(shape.bytes()).all(|(byte, expected)| match expected {
            b'0' => byte.is_ascii_digit(),
            _ => byte == expected,
        })
}

text_value!(
    Day,
    r"^\d{4}-\d{2}-\d{2}$",
    "a date as YYYY-MM-DD",
    |text| has_shape(text, "0000-00-00").then(|| NaiveDate::parse_from_str(text, "%Y-%m-%d").ok())?,
    "%Y-%m-%d"
);
text_value!(
    Month,
    r"^\d{4}-\d{2}$",
    "a month as YYYY-MM",
    |text| has_shape(text, "0000-00").then(|| NaiveDate::parse_from_str(&format!("{text}-01"), "%Y-%m-%d").ok())?,
    "%Y-%m"
);

impl ToSql<Text, Sqlite> for Day {
    fn to_sql<'b>(&'b self, out: &mut Output<'b, '_, Sqlite>) -> serialize::Result {
        out.set_value(self.to_string());
        Ok(IsNull::No)
    }
}

impl FromSql<Text, Sqlite> for Day {
    fn from_sql(bytes: <Sqlite as Backend>::RawValue<'_>) -> deserialize::Result<Self> {
        let text = <String as FromSql<Text, Sqlite>>::from_sql(bytes)?;
        // booking dates of transactions may carry a time
        text.get(..10).unwrap_or(&text).parse().map_err(Into::into)
    }
}

/// Store an enum under its serde name.
macro_rules! text_column {
    ($($type:ident),*) => {$(
        impl ToSql<Text, Sqlite> for $type {
            fn to_sql<'b>(&'b self, out: &mut Output<'b, '_, Sqlite>) -> serialize::Result {
                out.set_value(self.to_string());
                Ok(IsNull::No)
            }
        }

        impl FromSql<Text, Sqlite> for $type {
            fn from_sql(bytes: <Sqlite as Backend>::RawValue<'_>) -> deserialize::Result<Self> {
                let text = <String as FromSql<Text, Sqlite>>::from_sql(bytes)?;
                Ok(serde_json::from_value(serde_json::Value::String(text))?)
            }
        }

        impl fmt::Display for $type {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                match serde_json::to_value(self) {
                    Ok(serde_json::Value::String(text)) => f.write_str(&text),
                    _ => Err(fmt::Error),
                }
            }
        }
    )*};
}

text_column!(ItemKind, CostType, Debit, AccountKind, SecurityKind, GoalKind, Metric);

/// Whether a recurring payment still comes, judged by the last day for which its account has transactions.
#[typeshare]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamStatus {
    Active,
    /// Expected, but not booked
    Late,
    /// Did not come several times
    Ended,
}

/// How a budget item found its transactions.
#[typeshare]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchedBy {
    /// Its payee, which was set
    Payee,
    /// Its name is in the counterparty or the text, or a saving goes to the account of its pot
    Name,
    /// One word of its name is there, and amount and rhythm fit too
    Word,
    /// Same amount and rhythm, and nothing else fits
    Amount,
}

#[typeshare]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema, AsExpression, FromSqlRow)]
#[diesel(sql_type = Text)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    Income,
    #[default]
    Expense,
    Saving,
}

/// fixed: contracts and bills. security: insurance, pension. variable: what depends on behaviour.
#[typeshare]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema, AsExpression, FromSqlRow)]
#[diesel(sql_type = Text)]
#[serde(rename_all = "snake_case")]
pub enum CostType {
    Fixed,
    Security,
    Variable,
}

/// What leaves my account when costs are split: the full bill or only my share.
#[typeshare]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema, AsExpression, FromSqlRow)]
#[diesel(sql_type = Text)]
#[serde(rename_all = "snake_case")]
pub enum Debit {
    Full,
    Share,
}

#[typeshare]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, AsExpression, FromSqlRow)]
#[diesel(sql_type = Text)]
#[serde(rename_all = "snake_case")]
pub enum AccountKind {
    #[default]
    Checking,
    Savings,
    MoneyMarket,
    Depot,
    P2p,
    Crypto,
    Cash,
    Loan,
    Other,
}

#[typeshare]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema, AsExpression, FromSqlRow)]
#[diesel(sql_type = Text)]
#[serde(rename_all = "snake_case")]
pub enum SecurityKind {
    Stock,
    /// ETF, index fund or active fund: can be broken down into its holdings
    Fund,
    Bond,
    MoneyMarket,
    Commodity,
    Crypto,
    Cash,
    #[default]
    Other,
}

/// step: one of an ordered list of steps. yearly: a goal for this year. milestone: an amount to reach.
#[typeshare]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema, AsExpression, FromSqlRow)]
#[diesel(sql_type = Text)]
#[serde(rename_all = "snake_case")]
pub enum GoalKind {
    Step,
    Yearly,
    #[default]
    Milestone,
}

/// The figure that decides whether a goal is reached. debts: reached when at or below the target.
#[typeshare]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema, AsExpression, FromSqlRow)]
#[diesel(sql_type = Text)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
    Portfolio,
    NetWorth,
    EmergencyFund,
    EmergencyFundMonths,
    Debts,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_is_written_in_euros_and_kept_in_cents() {
        assert_eq!(serde_json::to_string(&Money(123_456)).unwrap(), "1234.56");
        assert_eq!(serde_json::from_str::<Money>("0.29").unwrap(), Money(29));
        assert_eq!(Money(-5).to_string(), "-0.05");
        assert!(serde_json::from_str::<Money>("1e300").is_err());
    }

    #[test]
    fn dates_are_strict() {
        assert!("2026-02-30".parse::<Day>().is_err());
        assert!("2026-2-3".parse::<Day>().is_err());
        assert!("2026-13".parse::<Month>().is_err());
        let day: Day = "2027-01-31".parse().unwrap();
        assert_eq!(day.add_months(1).to_string(), "2027-02-28");
        assert_eq!(day.month().to_string(), "2027-01");
        assert_eq!(day.month().add(1).day(31).to_string(), "2027-02-28");
        assert_eq!(day.month().last(), day);
    }

    #[test]
    fn enums_are_stored_under_their_json_name() {
        assert_eq!(AccountKind::MoneyMarket.to_string(), "money_market");
        assert_eq!(Metric::EmergencyFundMonths.to_string(), "emergency_fund_months");
    }
}
