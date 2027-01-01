use std::{
    fmt,
    str::FromStr,
};

use serde::{
    Deserialize,
    Serialize,
};
use typeshare::typeshare;

/// Which Rentablo system the user signs in to. Both offer the same wealthAPI.
#[typeshare]
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RentabloEnvironment {
    Sandbox,
    Production,
}

/// Stored in `providers.config_json`. The password is never stored.
/// Deliberately without `Debug`, so that the token cannot end up in a log.
#[derive(Serialize, Deserialize)]
pub struct RentabloConfig {
    pub environment: RentabloEnvironment,
    pub refresh_token: String,
    /// Whose accounts are stored, to refuse another user's sign-in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ConnectionType {
    FinApi,
    WealthApi,
    Netfonds,
}

impl ConnectionType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FinApi => "FIN_API",
            Self::WealthApi => "WEALTH_API",
            Self::Netfonds => "NETFONDS",
        }
    }
}

impl FromStr for ConnectionType {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "FIN_API" => Ok(Self::FinApi),
            "WEALTH_API" => Ok(Self::WealthApi),
            "NETFONDS" => Ok(Self::Netfonds),
            _ => Err(format!("Unknown Rentablo connection type: {}", value)),
        }
    }
}

/// A bank connection at Rentablo. Stored as `FIN_API:123` in `bank_connection_id`,
/// because the number alone is only unique per connection type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectionRef {
    pub kind: ConnectionType,
    pub id: i64,
}

impl fmt::Display for ConnectionRef {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}:{}", self.kind.as_str(), self.id)
    }
}

impl FromStr for ConnectionRef {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let invalid = || format!("Invalid Rentablo connection: {}", value);
        let (kind, id) = value.split_once(':').ok_or_else(invalid)?;
        Ok(Self {
            kind: kind.parse()?,
            id: id.parse().map_err(|_| invalid())?,
        })
    }
}

/// Result of asking the bank for new data.
#[derive(Debug, PartialEq, Eq)]
pub enum BankRefresh {
    UpToDate,
    /// Only the user can unlock newer data, through the web form.
    NeedsConfirmation,
}

#[derive(Deserialize)]
pub struct TokenReply {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub username: Option<String>,
}

#[derive(Deserialize)]
pub struct BankList {
    pub banks: Vec<RentabloBank>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RentabloBank {
    pub slug: String,
    pub name: String,
    pub city: Option<String>,
    pub multibanking_api_provider: ConnectionType,
    pub is_supported: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebForm {
    pub id: String,
    pub start_web_form_flow_url: String,
}

#[derive(Deserialize)]
pub struct AccountList {
    pub accounts: Vec<RentabloAccount>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RentabloAccount {
    pub id: i64,
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    pub currency: String,
    pub iban: Option<String>,
    pub bank_code: Option<String>,
    pub bank_name: Option<String>,
    pub account_holder_name: Option<String>,
    pub bank_connection_id: Option<i64>,
    pub bank_connection_type: Option<ConnectionType>,
}

impl RentabloAccount {
    /// `None` for accounts that the user maintains by hand at Rentablo.
    pub fn connection(&self) -> Option<ConnectionRef> {
        Some(ConnectionRef {
            kind: self.bank_connection_type?,
            id: self.bank_connection_id?,
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatusList {
    pub sync_statuses: Vec<SyncStatus>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    #[serde(default)]
    pub manual_sync_required: bool,
    #[serde(default)]
    pub background_sync_possible: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FinApiConnection {
    pub update_status: String,
    pub bank: FinApiBank,
}

#[derive(Deserialize)]
pub struct FinApiBank {
    pub id: i64,
}

#[derive(Deserialize)]
pub struct WealthApiReply {
    pub data: WealthApiConnection,
}

#[derive(Deserialize)]
pub struct WealthApiConnection {
    pub meta: WealthApiConnectionMeta,
}

#[derive(Deserialize)]
pub struct WealthApiConnectionMeta {
    pub connection_status: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProcess {
    pub process_id: String,
    pub status: String,
}

#[derive(Deserialize)]
pub struct TransactionPage {
    pub transactions: Vec<RentabloTransaction>,
    pub paging: Paging,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Paging {
    pub page: i64,
    pub total_count: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RentabloTransaction {
    pub id: i64,
    #[serde(rename = "type")]
    pub kind: String,
    pub amount: f64,
    pub currency: Option<String>,
    pub bank_booking_date: String,
    pub bank_booking_date_only: Option<String>,
    pub value_date: Option<String>,
    pub value_date_only: Option<String>,
    pub purpose: Option<String>,
    pub literal_type: Option<String>,
    pub counterpart_name: Option<String>,
    pub counterpart_iban: Option<String>,
    #[serde(default)]
    pub is_adjusting_entry: bool,
}
