pub mod gocardless;
pub mod local_csv;
pub mod local_mta;
pub mod rentablo;

use std::fmt;

use diesel::{
    query_dsl::methods::FilterDsl,
    ExpressionMethods,
    RunQueryDsl,
    SqliteConnection,
};
use typeshare::typeshare;

use super::trait_banking_api::BankingApi;

#[typeshare]
#[derive(Debug)]
pub enum BankingProviders {
    GoCardless,
    LocalCSV,
    LocalMTA,
    Rentablo,
}

impl fmt::Display for BankingProviders {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "{}",
            match self {
                BankingProviders::GoCardless => "GoCardless",
                BankingProviders::LocalCSV => "LocalCSV",
                BankingProviders::LocalMTA => "LocalMTA",
                BankingProviders::Rentablo => "Rentablo",
            }
        )
    }
}

pub enum ProviderInstance {
    GoCardless(gocardless::structs::GoCardless),
    LocalCSV(local_csv::LocalCSV),
    LocalMTA(local_mta::LocalMTA),
    Rentablo(rentablo::Rentablo),
}

impl BankingApi for ProviderInstance {
    async fn get_access_token(&self) -> Result<crate::banking::providers::gocardless::structs::AccessToken, crate::banking::apierror::ApiError> {
        match self {
            Self::GoCardless(g) => g.get_access_token().await,
            Self::LocalCSV(l) => l.get_access_token().await,
            Self::LocalMTA(m) => m.get_access_token().await,
            Self::Rentablo(r) => r.get_access_token().await,
        }
    }

    async fn get_banks_by_country(
        &self,
        country: &str,
    ) -> Result<Vec<crate::banking::providers::gocardless::structs::Bank>, crate::banking::apierror::ApiError> {
        match self {
            Self::GoCardless(g) => g.get_banks_by_country(country).await,
            Self::LocalCSV(l) => l.get_banks_by_country(country).await,
            Self::LocalMTA(m) => m.get_banks_by_country(country).await,
            Self::Rentablo(r) => r.get_banks_by_country(country).await,
        }
    }

    async fn connect_bank(
        &self,
        redirect: &str,
        institution_id: &str,
    ) -> Result<crate::banking::providers::gocardless::structs::BankConnection, crate::banking::apierror::ApiError> {
        match self {
            Self::GoCardless(g) => g.connect_bank(redirect, institution_id).await,
            Self::LocalCSV(l) => l.connect_bank(redirect, institution_id).await,
            Self::LocalMTA(m) => m.connect_bank(redirect, institution_id).await,
            Self::Rentablo(r) => r.connect_bank(redirect, institution_id).await,
        }
    }

    async fn disconnect_bank(&self, bank_connection_id: &str) -> Result<(), crate::banking::apierror::ApiError> {
        match self {
            Self::GoCardless(g) => g.disconnect_bank(bank_connection_id).await,
            Self::LocalCSV(l) => l.disconnect_bank(bank_connection_id).await,
            Self::LocalMTA(m) => m.disconnect_bank(bank_connection_id).await,
            Self::Rentablo(r) => r.disconnect_bank(bank_connection_id).await,
        }
    }

    async fn get_bank_accounts(
        &self,
        bank_connection_id: &str,
    ) -> Result<crate::banking::providers::gocardless::structs::BankAccounts, crate::banking::apierror::ApiError> {
        match self {
            Self::GoCardless(g) => g.get_bank_accounts(bank_connection_id).await,
            Self::LocalCSV(l) => l.get_bank_accounts(bank_connection_id).await,
            Self::LocalMTA(m) => m.get_bank_accounts(bank_connection_id).await,
            Self::Rentablo(r) => r.get_bank_accounts(bank_connection_id).await,
        }
    }

    async fn get_account_transactions(
        &self,
        account_id: &str,
    ) -> Result<crate::banking::providers::gocardless::structs::BankTransactions, crate::banking::apierror::ApiError> {
        match self {
            Self::GoCardless(g) => g.get_account_transactions(account_id).await,
            Self::LocalCSV(l) => l.get_account_transactions(account_id).await,
            Self::LocalMTA(m) => m.get_account_transactions(account_id).await,
            Self::Rentablo(r) => r.get_account_transactions(account_id).await,
        }
    }
}

/// Held from reading the stored Rentablo token until its replacement is stored, because Rentablo
/// may replace the token whenever it is used.
pub static RENTABLO_TOKEN_IN_USE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Replaces the stored configuration of a provider.
pub fn store_config(
    connection: &mut SqliteConnection,
    provider_id: i32,
    config: &impl serde::Serialize,
) -> Result<(), String> {
    use crate::schema::providers::dsl;

    let config_json = serde_json::to_string(config).map_err(|e| e.to_string())?;
    diesel::update(dsl::providers.filter(dsl::id.eq(provider_id)))
        .set((dsl::config_json.eq(config_json), dsl::updated_at.eq(chrono::Utc::now().to_rfc3339())))
        .execute(connection)
        .map_err(|e| format!("Error updating provider: {}", e))?;
    Ok(())
}

impl BankingProviders {
    pub fn list_providers() -> Vec<String> {
        vec![
            BankingProviders::GoCardless.to_string(),
            BankingProviders::LocalCSV.to_string(),
            BankingProviders::LocalMTA.to_string(),
            BankingProviders::Rentablo.to_string(),
        ]
    }

    pub fn from_string(str: &str) -> Option<BankingProviders> {
        match str {
            "GoCardless" => Some(BankingProviders::GoCardless),
            "LocalCSV" => Some(BankingProviders::LocalCSV),
            "LocalMTA" => Some(BankingProviders::LocalMTA),
            "Rentablo" => Some(BankingProviders::Rentablo),
            _ => None,
        }
    }

    pub async fn connect_provider(
        &self,
        connection: &mut SqliteConnection,
        app_data_path: std::path::PathBuf,
    ) -> Result<ProviderInstance, String> {
        match self {
            BankingProviders::GoCardless => {
                let provider = crate::schema::providers::table
                    .filter(crate::schema::providers::name.eq(self.to_string()))
                    .first::<crate::model::Provider>(connection)
                    .map_err(|e| e.to_string())?;

                let config: gocardless::structs::GoCardlessConfig = serde_json::from_str(&provider.config_json)
                    .map_err(|e| format!("Invalid config_json for GoCardless provider: {}", e))?;

                let gocardless = gocardless::structs::GoCardless::new(&config.secret_id, &config.secret_key)
                    .await
                    .map_err(|e| e.to_string())?;
                Ok(ProviderInstance::GoCardless(gocardless))
            }
            BankingProviders::LocalCSV => {
                Ok(ProviderInstance::LocalCSV(
                    crate::banking::providers::local_csv::LocalCSV::new(app_data_path)
                ))
            }
            BankingProviders::LocalMTA => {
                Ok(ProviderInstance::LocalMTA(
                    crate::banking::providers::local_mta::LocalMTA::new(app_data_path)
                ))
            }
            BankingProviders::Rentablo => {
                let _guard = RENTABLO_TOKEN_IN_USE.lock().await;

                let provider = crate::schema::providers::table
                    .filter(crate::schema::providers::name.eq(self.to_string()))
                    .first::<crate::model::Provider>(connection)
                    .map_err(|_| "Sign in to Rentablo first, under Settings, Providers.".to_string())?;
                let mut config: rentablo::structs::RentabloConfig = serde_json::from_str(&provider.config_json)
                    .map_err(|_| "The stored Rentablo sign-in is invalid. Sign in again under Settings, Providers.")?;

                let rentablo = rentablo::Rentablo::resume(&config).await.map_err(|e| e.to_string())?;
                if rentablo.refresh_token() != config.refresh_token {
                    config.refresh_token = rentablo.refresh_token().into();
                    store_config(connection, provider.id, &config)?;
                }
                Ok(ProviderInstance::Rentablo(rentablo))
            }
        }
    }
}
