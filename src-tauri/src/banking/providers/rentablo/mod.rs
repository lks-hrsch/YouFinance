//! Rentablo, a user-facing tenant of the wealthAPI. See
//! `doc/features/load-live-data-via-rentablo-into-database.md`.

pub mod structs;

#[cfg(test)]
pub(crate) mod test_server;
#[cfg(test)]
mod tests;

use std::time::Duration;

use reqwest::{
    Client,
    RequestBuilder,
    StatusCode,
    Url,
};
use serde::de::DeserializeOwned;
use serde_json::{
    json,
    Value,
};
use structs::*;
use tauri_plugin_log::log::error;

use super::{
    super::{
        apierror::*,
        trait_banking_api::BankingApi,
        utils::none_if_empty,
    },
    gocardless::structs::{
        AccessToken,
        Bank,
        BankAccounts,
        BankConnection,
        BankTransactions,
        CreditorAccount,
        DebtorAccount,
        Transaction,
        TransactionAmount,
        Transactions,
    },
};
use crate::model::BankInfo;

/// Path of the redirect after the web form, to tell it from a GoCardless redirect.
pub const REDIRECT_PATH: &str = "/rentablo";

const CASH_ACCOUNT: &str = "02_cash";
const SIGN_IN_EXPIRED: &str = "The Rentablo sign-in has expired. Sign in again under Settings, Providers.";
/// The stored token was accepted just before, so this is usually only the short-lived one.
const SESSION_ENDED: &str = "Rentablo ended the session. Try again, and if that does not help, sign in again under Settings, Providers.";

pub struct Rentablo {
    client: Client,
    base_url: String,
    access_token: String,
    refresh_token: String,
    username: Option<String>,
    poll_interval: Duration,
    poll_limit: u32,
}

impl RentabloEnvironment {
    fn base_url(self) -> String {
        // Lets a developer run the app against a local stand-in, never in a release build.
        #[cfg(debug_assertions)]
        if let Ok(url) = std::env::var("YOUFINANCE_RENTABLO_URL") {
            return url;
        }
        match self {
            Self::Sandbox => "https://sandbox.rentablo.de/api".into(),
            Self::Production => "https://rentablo.de/api".into(),
        }
    }
}

fn http_client() -> Result<Client, ApiError> {
    // Without redirects, so that the password is never forwarded to another address. Only encrypted,
    // except for the local stand-in of developers and tests.
    Ok(Client::builder()
        .https_only(!cfg!(any(debug_assertions, test)))
        .timeout(Duration::from_secs(60))
        .redirect(reqwest::redirect::Policy::none())
        .build()?)
}

fn failed(context: &str, status: StatusCode) -> ApiError {
    error!("rentablo: {} failed with HTTP {}", context, status.as_u16());
    ApiError::Custom(format!("Rentablo: {} failed (HTTP {})", context, status.as_u16()))
}

/// Parses a reply. Errors name only the position, because the body holds bank data.
fn parse<T: DeserializeOwned>(text: &str, context: &str) -> Result<T, ApiError> {
    serde_json::from_str(text).map_err(|e| {
        error!("rentablo: {}: unexpected reply ({:?}, line {}, column {})", context, e.classify(), e.line(), e.column());
        ApiError::Custom(format!("Rentablo: {} returned an unexpected reply", context))
    })
}

async fn request_token(client: &Client, base_url: &str, body: Value, rejected: &str) -> Result<TokenReply, ApiError> {
    let reply = client.post(format!("{}/oauth/access_token", base_url)).json(&body).send().await?;
    match reply.status() {
        StatusCode::OK => parse(&reply.text().await?, "signing in"),
        StatusCode::ACCEPTED => Err(ApiError::Custom(
            "This Rentablo account uses two-factor sign-in, which YouFinance does not support yet.".into(),
        )),
        StatusCode::BAD_REQUEST | StatusCode::UNAUTHORIZED => Err(ApiError::Custom(rejected.into())),
        StatusCode::EXPECTATION_FAILED => Err(ApiError::Custom("This Rentablo account is deactivated.".into())),
        status => Err(failed("signing in", status)),
    }
}

impl Rentablo {
    /// Signs in once with the password, which is not kept.
    pub async fn sign_in(environment: RentabloEnvironment, email: &str, password: &str) -> Result<Self, ApiError> {
        Self::sign_in_at(&environment.base_url(), email, password).await
    }

    /// Continues an earlier sign-in with the stored token.
    pub async fn resume(config: &RentabloConfig) -> Result<Self, ApiError> {
        Self::resume_at(&config.environment.base_url(), &config.refresh_token).await
    }

    async fn sign_in_at(base_url: &str, email: &str, password: &str) -> Result<Self, ApiError> {
        let client = http_client()?;
        let body = json!({ "grant_type": "password", "username": email, "password": password });
        let token = request_token(&client, base_url, body, "E-mail or password is not correct.").await?;
        let refresh_token = token
            .refresh_token
            .ok_or_else(|| ApiError::Custom("Rentablo returned no refresh token.".into()))?;
        Ok(Self::new(client, base_url, token.access_token, refresh_token, token.username))
    }

    async fn resume_at(base_url: &str, refresh_token: &str) -> Result<Self, ApiError> {
        let client = http_client()?;
        let body = json!({ "grant_type": "refresh_token", "refresh_token": refresh_token });
        let token = request_token(&client, base_url, body, SIGN_IN_EXPIRED).await?;
        let refresh_token = token.refresh_token.unwrap_or_else(|| refresh_token.into());
        Ok(Self::new(client, base_url, token.access_token, refresh_token, token.username))
    }

    fn new(
        client: Client,
        base_url: &str,
        access_token: String,
        refresh_token: String,
        username: Option<String>,
    ) -> Self {
        Self {
            client,
            base_url: base_url.into(),
            access_token,
            refresh_token,
            username,
            poll_interval: Duration::from_secs(2),
            poll_limit: 150,
        }
    }

    /// The token to store. Rentablo may replace it whenever it is used.
    pub fn refresh_token(&self) -> &str {
        &self.refresh_token
    }

    /// Name of the signed-in user, if Rentablo told it.
    pub fn username(&self) -> Option<&str> {
        self.username.as_deref()
    }

    async fn send(&self, request: RequestBuilder) -> Result<(StatusCode, String), ApiError> {
        let reply = request.bearer_auth(&self.access_token).send().await?;
        Ok((reply.status(), reply.text().await?))
    }

    async fn fetch<T: DeserializeOwned>(&self, request: RequestBuilder, context: &str) -> Result<T, ApiError> {
        let (status, text) = self.send(request).await?;
        if status == StatusCode::UNAUTHORIZED {
            return Err(ApiError::Custom(SESSION_ENDED.into()));
        }
        if !status.is_success() {
            return Err(failed(context, status));
        }
        parse(&text, context)
    }

    fn get(&self, path: &str) -> RequestBuilder {
        self.client.get(format!("{}{}", self.base_url, path))
    }

    pub async fn search_banks(&self, query: &str) -> Result<Vec<BankInfo>, ApiError> {
        let query = query.trim();
        if query.chars().count() < 2 {
            return Ok(vec![]);
        }
        let request = self.get("/v1/banks").query(&[("search", query), ("perPage", "50")]);
        let list: BankList = self.fetch(request, "searching banks").await?;
        Ok(list
            .banks
            .into_iter()
            .filter(|bank| bank.is_supported != Some(false))
            .map(|bank| BankInfo {
                id: format!("{}:{}", bank.multibanking_api_provider.as_str(), bank.slug),
                name: match none_if_empty(bank.city) {
                    Some(city) => format!("{} ({})", bank.name, city),
                    None => bank.name,
                },
            })
            .collect())
    }

    async fn open_web_form(&self, redirect: &str, mut body: Value) -> Result<WebForm, ApiError> {
        body["redirectUrl"] = json!(format!("{}{}", redirect, REDIRECT_PATH));
        let request = self.client.post(format!("{}/v2/tppWebForms", self.base_url)).json(&body);
        let context = "opening the web form";
        let (status, text) = self.send(request).await?;
        let form: WebForm = match status {
            StatusCode::UNAUTHORIZED => return Err(ApiError::Custom(SESSION_ENDED.into())),
            StatusCode::EXPECTATION_FAILED => {
                return Err(ApiError::Custom("This bank connection no longer exists at Rentablo. Connect the bank again.".into()));
            }
            status if !status.is_success() => return Err(failed(context, status)),
            _ => parse(&text, context)?,
        };

        // The link is opened on the user's computer, so accept nothing but an encrypted web page.
        let base = Url::parse(&self.base_url).ok();
        let is_safe = Url::parse(&form.start_web_form_flow_url).is_ok_and(|link| {
            link.scheme() == "https" || base.is_some_and(|base| link.scheme() == "http" && link.origin() == base.origin())
        });
        if !is_safe {
            return Err(ApiError::Custom("Rentablo returned an invalid link to the web form.".into()));
        }
        Ok(form)
    }

    /// Link to the web form where the user renews the bank's permission.
    pub async fn confirm_again(&self, redirect: &str, connection: ConnectionRef) -> Result<String, ApiError> {
        let body = json!({ "bankConnectionId": connection.id, "multibankingApiProvider": connection.kind.as_str() });
        Ok(self.open_web_form(redirect, body).await?.start_web_form_flow_url)
    }

    /// Cash accounts that are connected to a bank, optionally only those of certain connections.
    pub async fn cash_accounts(&self, connections: Option<&[ConnectionRef]>) -> Result<Vec<RentabloAccount>, ApiError> {
        let request = self.get("/v1/accounts").query(&[("type", CASH_ACCOUNT)]);
        let list: AccountList = self.fetch(request, "loading accounts").await?;
        Ok(list
            .accounts
            .into_iter()
            .filter(|account| account.kind == CASH_ACCOUNT)
            .filter(|account| {
                account.connection().is_some_and(|own| connections.is_none_or(|wanted| wanted.contains(&own)))
            })
            .collect())
    }

    async fn fin_api_connection(&self, id: i64) -> Result<FinApiConnection, ApiError> {
        self.fetch(self.get(&format!("/v2/bankConnections/{}", id)), "loading the bank connection").await
    }

    /// Waits until Rentablo has loaded the bank's data after the web form.
    pub async fn wait_until_imported(&self, connection: ConnectionRef) -> Result<(), ApiError> {
        for _ in 0..self.poll_limit {
            let status = match connection.kind {
                ConnectionType::WealthApi => {
                    let request = self.get(&format!("/v3/wealth_api/bank_connections/{}", connection.id));
                    let reply: WealthApiReply = self.fetch(request, "loading the bank connection").await?;
                    reply.data.meta.connection_status
                }
                _ => self.fin_api_connection(connection.id).await?.update_status,
            };
            match status.as_str() {
                "READY" | "SUCCESS" => return Ok(()),
                "FAILED" => return Err(ApiError::Custom("The bank's data could not be read. Connect the bank again.".into())),
                _ => tokio::time::sleep(self.poll_interval).await,
            }
        }
        Err(ApiError::Custom("Rentablo is still loading the bank's data. Try again in a few minutes.".into()))
    }

    /// Asks the bank for new data where that works without the user.
    pub async fn refresh_from_bank(
        &self,
        connection: ConnectionRef,
        account_ids: &[String],
    ) -> Result<BankRefresh, ApiError> {
        let mut query: Vec<(&str, &str)> = account_ids.iter().map(|id| ("accountId", id.as_str())).collect();
        query.push(("cutoff", "1")); // older than a day counts as outdated
        let request = self.get("/v1/accounts/manualSyncRequired").query(&query);
        let statuses = self.fetch::<SyncStatusList>(request, "checking the bank connection").await?.sync_statuses;

        let in_background = connection.kind == ConnectionType::FinApi
            && statuses.iter().any(|status| status.background_sync_possible);
        if in_background && self.update_in_background(connection.id).await? {
            return Ok(BankRefresh::UpToDate);
        }
        if statuses.iter().any(|status| status.manual_sync_required) {
            return Ok(BankRefresh::NeedsConfirmation);
        }
        Ok(BankRefresh::UpToDate)
    }

    /// Returns `false` if the bank wants the user to confirm the access first.
    async fn update_in_background(&self, connection_id: i64) -> Result<bool, ApiError> {
        let context = "updating the bank connection";
        let bank_id = self.fin_api_connection(connection_id).await?.bank.id;
        let request = self
            .client
            .put(format!("{}/v2/bankConnections/{}/update", self.base_url, connection_id))
            .json(&json!({ "bankId": bank_id }));
        let (status, text) = self.send(request).await?;
        if status == StatusCode::UNAUTHORIZED {
            return Ok(false); // WEB_FORM_REQUIRED or BANKING_PIN_REQUIRED
        }
        if !status.is_success() {
            return Err(failed(context, status));
        }

        let mut process: UpdateProcess = parse(&text, context)?;
        for _ in 0..self.poll_limit {
            match process.status.as_str() {
                "SUCCESS" => return Ok(true),
                "FAILED" => return Ok(false),
                _ => tokio::time::sleep(self.poll_interval).await,
            }
            let path = format!("/v2/bankConnections/updateProcess/{}", process.process_id);
            process = self.fetch(self.get(&path), context).await?;
        }
        Err(ApiError::Custom("The bank is still sending data. Sync again in a few minutes.".into()))
    }

    async fn all_transactions(&self, account_id: &str) -> Result<Vec<RentabloTransaction>, ApiError> {
        let mut transactions: Vec<RentabloTransaction> = Vec::new();
        // The documentation does not say whether pages count from 0 or 1, so the first reply decides.
        let mut page: Option<i64> = None;
        loop {
            let mut query =
                vec![("accountId", account_id.to_string()), ("perPage", "500".into()), ("order", "id asc".into())];
            query.extend(page.map(|page| ("page", page.to_string())));
            let request = self.get("/v1/transactions").query(&query);
            let reply: TransactionPage = self.fetch(request, "loading transactions").await?;

            let is_empty = reply.transactions.is_empty();
            transactions.extend(reply.transactions);
            if transactions.len() >= reply.paging.total_count {
                return Ok(transactions);
            }
            if is_empty || page.is_some_and(|requested| requested != reply.paging.page) {
                return Err(ApiError::Custom(format!(
                    "Rentablo returned only {} of {} transactions. Sync again later.",
                    transactions.len(),
                    reply.paging.total_count
                )));
            }
            page = Some(reply.paging.page + 1);
        }
    }
}

/// Calendar day of a date. The time of Rentablo's date-time fields carries no meaning.
fn day(only: Option<String>, date_time: Option<&str>) -> Option<String> {
    only.or_else(|| date_time?.get(..10).map(Into::into))
}

fn to_transaction(source: RentabloTransaction, account: &RentabloAccount) -> Transaction {
    // For these two types the direction is fixed, whatever the sign of the amount.
    let amount = match source.kind.as_str() {
        "withdrawal" => -source.amount.abs(),
        "deposit" => source.amount.abs(),
        _ => source.amount,
    };
    let own = (none_if_empty(account.account_holder_name.clone()), none_if_empty(account.iban.clone()));
    let counterpart = (none_if_empty(source.counterpart_name), none_if_empty(source.counterpart_iban));
    let ((debtor_name, debtor_iban), (creditor_name, creditor_iban)) =
        if amount < 0.0 { (own, counterpart) } else { (counterpart, own) };

    Transaction {
        transaction_id: Some(source.id.to_string()),
        debtor_name,
        creditor_name,
        debtor_account: Some(DebtorAccount { iban: debtor_iban }),
        creditor_account: Some(CreditorAccount {
            iban: creditor_iban,
            bban: None,
            pan: None,
            masked_pan: None,
            msisdn: None,
            currency: None,
        }),
        transaction_amount: TransactionAmount {
            currency: source.currency.unwrap_or_else(|| account.currency.clone()),
            amount: amount.to_string(),
        },
        booking_date: day(source.bank_booking_date_only, Some(&source.bank_booking_date)),
        booking_date_time: None,
        value_date: day(source.value_date_only, source.value_date.as_deref()),
        value_date_time: None,
        remittance_information_unstructured: none_if_empty(source.purpose),
        bank_transaction_code: none_if_empty(source.literal_type),
        balance_after_minor: None,
    }
}

impl BankingApi for Rentablo {
    async fn get_access_token(&self) -> Result<AccessToken, ApiError> {
        Err(ApiError::Custom("Rentablo signs in with e-mail and password".into()))
    }

    /// Rentablo knows thousands of banks and only offers a search, see `search_banks`.
    async fn get_banks_by_country(&self, _country: &str) -> Result<Vec<Bank>, ApiError> {
        Ok(vec![])
    }

    async fn connect_bank(&self, redirect: &str, institution_id: &str) -> Result<BankConnection, ApiError> {
        let (kind, slug) = institution_id
            .split_once(':')
            .ok_or_else(|| ApiError::Custom(format!("Invalid Rentablo bank: {}", institution_id)))?;
        let form = self
            .open_web_form(redirect, json!({ "bankSlug": slug, "multibankingApiProvider": kind }))
            .await?;
        Ok(BankConnection {
            id: Some(form.id),
            created: None,
            redirect: None,
            status: None,
            institution_id: institution_id.into(),
            agreement: None,
            reference: None,
            accounts: None,
            user_language: None,
            link: Some(form.start_web_form_flow_url),
            ssn: None,
            account_selection: None,
            redirect_immediate: None,
        })
    }

    async fn disconnect_bank(&self, _bank_connection_id: &str) -> Result<(), ApiError> {
        Err(ApiError::Custom("Bank connections are removed on the Rentablo website".into()))
    }

    async fn get_bank_accounts(&self, bank_connection_id: &str) -> Result<BankAccounts, ApiError> {
        let connection: ConnectionRef = bank_connection_id.parse()?;
        let accounts = self.cash_accounts(Some(&[connection])).await?;
        Ok(BankAccounts {
            id: bank_connection_id.into(),
            status: String::new(),
            agreements: None,
            accounts: accounts.iter().map(|account| account.id.to_string()).collect(),
            reference: String::new(),
        })
    }

    async fn get_account_transactions(&self, account_id: &str) -> Result<BankTransactions, ApiError> {
        let request = self.get("/v1/accounts").query(&[("id", account_id)]);
        let list: AccountList = self.fetch(request, "loading the account").await?;
        let account = list
            .accounts
            .into_iter()
            .find(|account| account.id.to_string() == account_id)
            .ok_or_else(|| {
                ApiError::Custom("An account no longer exists at Rentablo. Its stored transactions stay until you delete the account here.".into())
            })?;

        let booked = self
            .all_transactions(account_id)
            .await?
            .into_iter()
            // Invented by Rentablo to balance accounts that are maintained by hand.
            .filter(|transaction| !transaction.is_adjusting_entry)
            .map(|transaction| to_transaction(transaction, &account))
            .collect();
        Ok(BankTransactions {
            transactions: Transactions { booked, pending: vec![] },
        })
    }
}
