use std::{
    collections::{
        HashMap,
        HashSet,
    },
    path::{
        Path,
        PathBuf,
    },
};

use diesel::{
    ExpressionMethods,
    QueryDsl,
    QueryResult,
    RunQueryDsl,
    SelectableHelper,
    SqliteConnection,
};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_log::log::debug;
use tokio::sync::Mutex;
use chrono::Utc;

use crate::{
    banking::{
        apierror::ApiError,
        providers::{
            rentablo::{
                structs::BankRefresh,
                Rentablo,
            },
            BankingProviders,
            ProviderInstance,
        },
        sync::{classify_dedup_outcome, DeduplicationOutcome},
        trait_banking_api::BankingApi,
        utils::{
            normalize_date,
            normalize_iban,
        },
    },
    database::DatabaseState,
    model::*,
};

const CONFIRM_ACCESS: &str = "Your bank wants you to confirm the access again before it delivers new transactions. Use \"Reconfirm\" under Settings, Bank Accounts.";

/// A transaction together with the provider's own id for it, if that id is stable.
struct IncomingTransaction {
    transaction: NewTransaction,
    external_id: Option<String>,
}

fn transform_transaction(
    old_trans: &crate::banking::providers::gocardless::structs::Transaction,
    bank_account_id: i32,
) -> Result<NewTransaction, String> {
    let debtor_iban = old_trans.debtor_account.as_ref().map(|account| account.iban.clone()).flatten();
    let creditor_iban = old_trans
        .creditor_account
        .as_ref()
        .map(|account| account.iban.clone())
        .flatten();
    let amount_f64: f64 = old_trans.transaction_amount.amount.parse()
        .map_err(|_| format!("Invalid amount format: '{}'", old_trans.transaction_amount.amount))?;
    let amount_minor: i32 = (amount_f64 * 100.0).round() as i32;
    let booking_date = old_trans.booking_date.clone().unwrap_or_default();
    let booking_text = old_trans.bank_transaction_code.clone().unwrap_or_default();

    Ok(NewTransaction {
        booking_text,
        debtor_name: old_trans.debtor_name.clone(),
        debtor_iban,
        debtor_bic: None,
        creditor_name: old_trans.creditor_name.clone(),
        creditor_iban,
        creditor_bic: None,
        amount_minor,
        currency_code: old_trans.transaction_amount.clone().currency,
        booking_date: normalize_date(&booking_date),
        value_date: old_trans.value_date.clone(),
        balance_after_minor: old_trans.balance_after_minor,
        mandate_reference: None,
        remittance_information: old_trans.remittance_information_unstructured.clone(),
        bank_account_id,
    })
}

async fn sync_accounts_internal(
    app_handle: AppHandle,
    database_state: &Mutex<DatabaseState>,
    accounts_to_sync: Vec<BankAccountProvider>,
) -> Result<BankAccountSyncReport, String> {
    let connection = &mut database_state.lock().await.connection();
    let app_data_dir = app_handle.path().app_data_dir().map_err(|e: tauri::Error| e.to_string())?;
    Ok(sync_accounts(connection, &app_data_dir, &accounts_to_sync).await)
}

/// Syncs all given accounts. A failing account is reported and does not stop the others.
async fn sync_accounts(
    connection: &mut SqliteConnection,
    app_data_dir: &Path,
    accounts_to_sync: &[BankAccountProvider],
) -> BankAccountSyncReport {
    let mut report = BankAccountSyncReport::default();
    // Connect each provider once per sync, and ask each bank for new data once per sync.
    let mut providers: HashMap<i32, Result<ProviderInstance, String>> = HashMap::new();
    let mut refreshed_connections: HashSet<String> = HashSet::new();

    for account in accounts_to_sync {
        if !providers.contains_key(&account.provider_id) {
            let provider = connect_by_id(connection, account.provider_id, app_data_dir.to_path_buf()).await;
            if let Err(error) = &provider {
                report.messages.push(error.clone());
            }
            providers.insert(account.provider_id, provider);
        }
        let Some(Ok(provider)) = providers.get(&account.provider_id) else {
            continue; // already reported
        };

        if let ProviderInstance::Rentablo(rentablo) = provider {
            if refreshed_connections.insert(account.bank_connection_id.clone()) {
                let ids: Vec<String> = accounts_to_sync
                    .iter()
                    .filter(|other| other.provider_id == account.provider_id)
                    .filter(|other| other.bank_connection_id == account.bank_connection_id)
                    .filter_map(|other| other.external_account_id.clone())
                    .collect();
                match refresh_rentablo(rentablo, &account.bank_connection_id, &ids).await {
                    Ok(BankRefresh::UpToDate) => {}
                    Ok(BankRefresh::NeedsConfirmation) => {
                        report.needs_confirmation.push(account.bank_connection_id.clone());
                    }
                    // Still load what Rentablo already has.
                    Err(error) => report.messages.push(error),
                }
            }
        }

        if let Err(error) = sync_account_internal(connection, provider, account).await {
            report.messages.push(error);
        }
    }

    if !report.needs_confirmation.is_empty() {
        report.messages.push(CONFIRM_ACCESS.into());
    }
    report
}

async fn connect_by_id(
    connection: &mut SqliteConnection,
    provider_id: i32,
    app_data_dir: PathBuf,
) -> Result<ProviderInstance, String> {
    use crate::schema::providers::dsl as providers_dsl;

    let provider: Provider = providers_dsl::providers
        .filter(providers_dsl::id.eq(provider_id))
        .first::<Provider>(connection)
        .map_err(|e| format!("Failed to load provider {}: {}", provider_id, e))?;
    BankingProviders::from_string(&provider.name)
        .ok_or_else(|| format!("Invalid provider: {}", provider.name))?
        .connect_provider(connection, app_data_dir)
        .await
}

async fn refresh_rentablo(
    rentablo: &Rentablo,
    bank_connection_id: &str,
    account_ids: &[String],
) -> Result<BankRefresh, String> {
    rentablo
        .refresh_from_bank(bank_connection_id.parse()?, account_ids)
        .await
        .map_err(|e| e.to_string())
}

async fn sync_account_internal(
    connection: &mut SqliteConnection,
    provider: &ProviderInstance,
    account: &BankAccountProvider,
) -> Result<(), String> {
    use crate::schema::bank_account_providers::dsl as bap_dsl;

    let account_id_str = account.external_account_id.clone().unwrap_or_default();
    let account_transactions = provider
        .get_account_transactions(&account_id_str)
        .await
        .map_err(|e: ApiError| format!("Failed to fetch transactions from provider for account {}: {}", account.id, e))?;

    // Only for Rentablo: links that GoCardless syncs stored so far have no id to compare with.
    let has_stable_ids = matches!(provider, ProviderInstance::Rentablo(_));
    let incoming: Vec<IncomingTransaction> = account_transactions
        .transactions
        .booked
        .iter()
        .map(|elem| {
            Ok(IncomingTransaction {
                transaction: transform_transaction(elem, account.bank_account_id)?,
                external_id: elem.transaction_id.clone().filter(|_| has_stable_ids),
            })
        })
        .collect::<Result<Vec<_>, String>>()
        .map_err(|e| format!("Failed to transform transactions: {}", e))?;

    let conflicts = save_transactions(connection, &incoming, account.provider_id, account.bank_account_id)?;
    if !conflicts.is_empty() {
        return Err(format!(
            "Sync completed with data conflicts:\n{}",
            conflicts.join("\n")
        ));
    }

    // Update last_synced_at for this bank_account_provider
    let now = Utc::now().to_rfc3339();
    diesel::update(bap_dsl::bank_account_providers.filter(bap_dsl::id.eq(account.id)))
        .set(bap_dsl::last_synced_at.eq(&now))
        .execute(connection)
        .map_err(|e| format!("Failed to update last_synced_at for account {}: {}", account.id, e))?;
    Ok(())
}

/// What is already stored, as far as it matters for recognising a payment.
struct StoredPayments {
    /// Transactions that the syncing provider delivered before.
    delivered: HashSet<i32>,
    /// The syncing provider's own ids of these transactions.
    known_ids: HashSet<String>,
    /// IBANs of the accounts, by account id. Missing for GoCardless, which does not tell them.
    own_ibans: HashMap<i32, String>,
}

impl StoredPayments {
    fn load(connection: &mut SqliteConnection, provider_id: i32) -> QueryResult<Self> {
        use crate::schema::{
            bank_accounts::dsl as accounts_dsl,
            transaction_providers::dsl as tp_dsl,
        };

        let links: Vec<(i32, Option<String>)> = tp_dsl::transaction_providers
            .filter(tp_dsl::provider_id.eq(provider_id))
            .select((tp_dsl::transaction_id, tp_dsl::external_id))
            .load(connection)?;
        let accounts: Vec<(i32, Option<String>)> =
            accounts_dsl::bank_accounts.select((accounts_dsl::id, accounts_dsl::iban)).load(connection)?;
        Ok(Self {
            delivered: links.iter().map(|(transaction_id, _)| *transaction_id).collect(),
            known_ids: links.into_iter().filter_map(|(_, external_id)| external_id).collect(),
            own_ibans: accounts
                .into_iter()
                .filter_map(|(account_id, iban)| Some((account_id, normalize_iban(iban.as_deref())?)))
                .collect(),
        })
    }
}

/// Saves the transactions of one account, all or none of them. Returns a message for each
/// transaction that contradicts a stored one.
fn save_transactions(
    connection: &mut SqliteConnection,
    incoming: &[IncomingTransaction],
    provider_id: i32,
    account_id: i32,
) -> Result<Vec<String>, String> {
    connection
        .immediate_transaction(|connection| {
            let mut conflicts = Vec::new();
            let mut stored = StoredPayments::load(connection, provider_id)?;

            for IncomingTransaction { transaction, external_id } in incoming {
                if external_id.as_ref().is_some_and(|id| !stored.known_ids.insert(id.clone())) {
                    continue;
                }

                let maybe_existing = find_existing_transaction(connection, transaction, external_id.is_some(), &stored)?;
                let transaction_id = match classify_dedup_outcome(maybe_existing.as_ref(), account_id) {
                    DeduplicationOutcome::New => insert_transaction(connection, transaction)?,
                    DeduplicationOutcome::SameAccount { existing_id } => {
                        if let Some(conflict_msg) = check_transaction_conflict(maybe_existing.as_ref().unwrap(), transaction) {
                            conflicts.push(format!(
                                "[account {}] transaction {} {} {}: {}",
                                account_id, transaction.booking_date, transaction.amount_minor, transaction.currency_code, conflict_msg
                            ));
                            continue;
                        }
                        existing_id
                    }
                    DeduplicationOutcome::CrossAccount { existing_id, .. } => {
                        debug!("cross-account dedup: matches existing id={}", existing_id);
                        existing_id
                    }
                };
                upsert_provider_link(connection, transaction_id, provider_id, external_id)?;
                stored.delivered.insert(transaction_id);
            }
            Ok(conflicts)
        })
        .map_err(|e: diesel::result::Error| format!("Failed to save transactions: {}", e))
}

/// Inserts a new transaction and returns its id.
/// Must run inside a database transaction, so that the newest row is the inserted one.
fn insert_transaction(connection: &mut SqliteConnection, transaction: &NewTransaction) -> QueryResult<i32> {
    use crate::schema::transactions::dsl as transactions_dsl;

    diesel::insert_into(transactions_dsl::transactions)
        .values(transaction)
        .execute(connection)?;
    transactions_dsl::transactions
        .select(transactions_dsl::id)
        .order(transactions_dsl::id.desc())
        .first(connection)
}

/// Idempotently adds a provider link to an existing transaction.
fn upsert_provider_link(
    connection: &mut SqliteConnection,
    transaction_id: i32,
    provider_id: i32,
    external_id: &Option<String>,
) -> QueryResult<()> {
    use crate::schema::transaction_providers::dsl as tp_dsl;

    diesel::insert_into(tp_dsl::transaction_providers)
        .values(&NewTransactionProvider {
            transaction_id,
            provider_id,
            external_id: external_id.clone(),
        })
        .on_conflict_do_nothing()
        .execute(connection)?;
    Ok(())
}

/// Finds a stored transaction that is the same real-world payment.
///
/// Date and amount must be equal, and one of these must hold:
/// - Both belong to the same real account and name the same counterpart. This ignores who is
///   debtor and who is creditor, because CSV and MTA files always name the own account as debtor.
/// - Debtor and creditor IBAN are equal. This is for accounts without a known IBAN, and for
///   payments that the same provider delivers again, for example after a reconnect.
///
/// With `has_own_id`, transactions that this provider already delivered never match: another id
/// means another payment. `remittance_information` is ignored, it varies between providers.
fn find_existing_transaction(
    connection: &mut SqliteConnection,
    transaction: &NewTransaction,
    has_own_id: bool,
    stored: &StoredPayments,
) -> QueryResult<Option<Transaction>> {
    use crate::schema::transactions::dsl as transactions_dsl;

    let candidates = transactions_dsl::transactions
        .filter(transactions_dsl::booking_date.eq(&transaction.booking_date))
        .filter(transactions_dsl::amount_minor.eq(transaction.amount_minor))
        .order(transactions_dsl::id)
        .select(Transaction::as_select())
        .load::<Transaction>(connection)?;

    let own_iban = stored.own_ibans.get(&transaction.bank_account_id);
    let has_iban = transaction.debtor_iban.is_some() || transaction.creditor_iban.is_some();
    Ok(candidates.into_iter().find(|candidate| {
        let is_delivered = stored.delivered.contains(&candidate.id);
        if is_delivered && has_own_id {
            return false;
        }

        let candidate_iban = stored.own_ibans.get(&candidate.bank_account_id);
        if let (Some(own), Some(candidate_own)) = (own_iban, candidate_iban) {
            let is_same = own == candidate_own
                && counterpart_iban(own, &transaction.debtor_iban, &transaction.creditor_iban)
                    == counterpart_iban(own, &candidate.debtor_iban, &candidate.creditor_iban);
            if is_same || !is_delivered {
                return is_same;
            }
        }
        candidate.debtor_iban == transaction.debtor_iban
            && candidate.creditor_iban == transaction.creditor_iban
            // Without any IBAN, nothing proves that payments of two accounts are the same.
            && (is_delivered || has_iban || candidate.bank_account_id == transaction.bank_account_id)
    }))
}

fn counterpart_iban(own: &str, debtor: &Option<String>, creditor: &Option<String>) -> Option<String> {
    [debtor, creditor].into_iter().filter_map(|iban| normalize_iban(iban.as_deref())).find(|iban| iban != own)
}

/// Checks if the stored transaction matches the incoming transaction on immutable financial fields.
///
/// Only checks `amount` and `currency` — the financial identity that must never change.
/// Ignores `title`, `remittance_information`, `debitor_name`, `creditor_name` as these
/// legitimately vary between providers (truncation, language, encoding).
fn check_transaction_conflict(existing: &Transaction, incoming: &NewTransaction) -> Option<String> {
    if existing.amount_minor != incoming.amount_minor {
        return Some(format!(
            "amount mismatch: stored={}, incoming={}",
            existing.amount_minor, incoming.amount_minor
        ));
    }
    if existing.currency_code != incoming.currency_code {
        return Some(format!(
            "currency mismatch: stored={}, incoming={}",
            existing.currency_code, incoming.currency_code
        ));
    }
    None
}

/// Tries every account, and then fails with everything that the user has to know.
#[tauri::command]
pub async fn sync_all_accounts(
    app_handle: AppHandle,
    database_state: State<'_, Mutex<DatabaseState>>,
) -> Result<(), String> {
    debug!("commands::bank_account_transactions::sync_all_accounts");
    use crate::schema::bank_account_providers::dsl::*;

    let all_accounts: Vec<BankAccountProvider>;
    {
        let connection = &mut database_state.lock().await.connection();
        all_accounts = bank_account_providers
            .select(BankAccountProvider::as_select())
            .load(connection)
            .map_err(|e| format!("Failed to load accounts: {}", e))?;
    }

    let report = sync_accounts_internal(app_handle, &database_state, all_accounts).await?;
    if report.messages.is_empty() {
        Ok(())
    } else {
        Err(report.messages.join("\n"))
    }
}

#[tauri::command]
pub async fn sync_provider_accounts(
    app_handle: AppHandle,
    database_state: State<'_, Mutex<DatabaseState>>,
    p_id: i32,
) -> Result<BankAccountSyncReport, String> {
    debug!("commands::bank_account_transactions::sync_provider_accounts: {}", p_id);
    use crate::schema::bank_account_providers::dsl::*;

    let filtered_accounts: Vec<BankAccountProvider>;
    {
        let connection = &mut database_state.lock().await.connection();
        filtered_accounts = bank_account_providers
            .filter(provider_id.eq(p_id))
            .select(BankAccountProvider::as_select())
            .load(connection)
            .map_err(|e| format!("Failed to load accounts for provider {}: {}", p_id, e))?;
    }

    sync_accounts_internal(app_handle, &database_state, filtered_accounts).await
}

#[tauri::command]
pub async fn sync_account(
    app_handle: AppHandle,
    database_state: State<'_, Mutex<DatabaseState>>,
    target_account_id: i32,
) -> Result<BankAccountSyncReport, String> {
    debug!("commands::bank_account_transactions::sync_account");
    use crate::schema::bank_account_providers::dsl::*;

    let filtered_accounts: Vec<BankAccountProvider>;
    {
        let connection = &mut database_state.lock().await.connection();
        filtered_accounts = bank_account_providers
            .filter(id.eq(target_account_id))
            .select(BankAccountProvider::as_select())
            .load(connection)
            .map_err(|e| format!("Failed to load account {}: {}", target_account_id, e))?;
    }

    sync_accounts_internal(app_handle, &database_state, filtered_accounts).await
}



#[tauri::command]
pub async fn get_transactions(database_state: State<'_, Mutex<DatabaseState>>) -> Result<Vec<Transaction>, String> {
    debug!("commands::bank_account_transactions::get_transactions");
    use crate::schema::transactions::dsl::*;

    let connection = &mut database_state.lock().await.connection();

    let all_transactions: Vec<Transaction> = transactions
        .select(Transaction::as_select())
        .order_by(booking_date.desc())
        .load(connection)
        .map_err(|e| format!("Failed to load transactions: {}", e))?;

    Ok(all_transactions)
}

#[tauri::command]
pub async fn get_transactions_with_providers(database_state: State<'_, Mutex<DatabaseState>>) -> Result<Vec<TransactionWithProviders>, String> {
    debug!("commands::bank_account_transactions::get_transactions_with_providers");
    use crate::schema::{
        providers::dsl as providers_dsl,
        transaction_providers::dsl as tp_dsl,
        transactions::dsl as transactions_dsl,
    };

    let connection = &mut database_state.lock().await.connection();

    let all_transactions: Vec<Transaction> = transactions_dsl::transactions
        .select(Transaction::as_select())
        .order_by(transactions_dsl::booking_date.desc())
        .load(connection)
        .map_err(|e| format!("Failed to load transactions: {}", e))?;

    let mut result = Vec::new();

    for transaction in all_transactions {
        let provider_names: Vec<String> = tp_dsl::transaction_providers
            .filter(tp_dsl::transaction_id.eq(transaction.id))
            .inner_join(providers_dsl::providers)
            .select(providers_dsl::name)
            .load::<String>(connection)
            .unwrap_or_default();

        result.push(TransactionWithProviders {
            transaction,
            providers: provider_names,
        });
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tauri::async_runtime::block_on;

    use super::*;
    use crate::{
        banking::providers::rentablo::test_server::TestServer,
        database::test_connection,
    };

    const OWN_IBAN: &str = "DE00OWN";
    const SHOP_IBAN: &str = "DE00SHOP";

    fn add_provider(connection: &mut SqliteConnection, name: &str) -> i32 {
        use crate::schema::providers::dsl as providers_dsl;
        diesel::insert_into(providers_dsl::providers)
            .values(&NewProvider { name: name.into(), config_json: "{}".into() })
            .execute(connection)
            .unwrap();
        providers_dsl::providers.select(providers_dsl::id).order(providers_dsl::id.desc()).first(connection).unwrap()
    }

    fn add_account(connection: &mut SqliteConnection, name: &str) -> i32 {
        add_account_with_iban(connection, name, None)
    }

    fn add_account_with_iban(connection: &mut SqliteConnection, name: &str, iban: Option<&str>) -> i32 {
        use crate::schema::bank_accounts::dsl as accounts_dsl;
        diesel::insert_into(accounts_dsl::bank_accounts)
            .values(&NewBankAccount { name: name.into(), iban: iban.map(Into::into), bic: None, owner_name: None, currency_code: None })
            .execute(connection)
            .unwrap();
        accounts_dsl::bank_accounts.select(accounts_dsl::id).order(accounts_dsl::id.desc()).first(connection).unwrap()
    }

    fn payment(account: i32, amount_minor: i32, debtor: Option<&str>, creditor: Option<&str>) -> NewTransaction {
        NewTransaction {
            booking_text: "Kartenzahlung".into(),
            debtor_name: None,
            debtor_iban: debtor.map(Into::into),
            debtor_bic: None,
            creditor_name: None,
            creditor_iban: creditor.map(Into::into),
            creditor_bic: None,
            amount_minor,
            currency_code: "EUR".into(),
            booking_date: "2026-12-01".into(),
            value_date: None,
            balance_after_minor: None,
            mandate_reference: None,
            remittance_information: None,
            bank_account_id: account,
        }
    }

    fn with_id(transaction: NewTransaction, external_id: &str) -> IncomingTransaction {
        IncomingTransaction { transaction, external_id: Some(external_id.into()) }
    }

    fn without_id(transaction: NewTransaction) -> IncomingTransaction {
        IncomingTransaction { transaction, external_id: None }
    }

    fn transaction_count(connection: &mut SqliteConnection) -> i64 {
        crate::schema::transactions::table.count().get_result(connection).unwrap()
    }

    fn connect_account(connection: &mut SqliteConnection, account: i32, provider: i32, external_id: &str) {
        diesel::insert_into(crate::schema::bank_account_providers::table)
            .values(&NewBankAccountProvider {
                bank_account_id: account,
                provider_id: provider,
                bank_connection_id: "FIN_API:7".into(),
                institution_id: None,
                external_account_id: Some(external_id.into()),
                last_synced_at: None,
            })
            .execute(connection)
            .unwrap();
    }

    #[test]
    fn a_sync_keeps_the_new_token_and_reports_what_failed() {
        use crate::schema::{
            bank_account_providers::dsl as bap_dsl,
            providers::dsl as providers_dsl,
        };

        let server = TestServer::start(|request| {
            let (path, query) = request.target.split_once('?').unwrap_or((&request.target, ""));
            let reply = match path {
                "/api/oauth/access_token" => {
                    assert!(request.body.contains("old-token"));
                    json!({"access_token": "a", "refresh_token": "new-token"})
                }
                "/api/v1/accounts/manualSyncRequired" => {
                    json!({"syncStatuses": [{"manualSyncRequired": true, "backgroundSyncPossible": false}]})
                }
                "/api/v1/accounts" if query == "id=2" => {
                    json!({"accounts": [{"id": 2, "type": "02_cash", "name": "Giro", "currency": "EUR", "iban": OWN_IBAN}]})
                }
                "/api/v1/transactions" => {
                    let transaction = json!({"id": 11, "type": "withdrawal", "amount": -3.5, "bankBookingDate": "2026-12-01T00:00:00Z"});
                    json!({"transactions": [transaction], "paging": {"page": 0, "totalCount": 1}})
                }
                _ => return (500, "{}".into()),
            };
            (200, reply.to_string())
        });
        // Only this test reads the address from the environment.
        std::env::set_var("YOUFINANCE_RENTABLO_URL", &server.base_url);

        let connection = &mut test_connection();
        let provider = add_provider(connection, "Rentablo");
        diesel::update(providers_dsl::providers)
            .set(providers_dsl::config_json.eq(r#"{"environment":"sandbox","refresh_token":"old-token","user":"erika"}"#))
            .execute(connection)
            .unwrap();
        for external_id in ["1", "2"] {
            let account = add_account(connection, "Giro");
            connect_account(connection, account, provider, external_id);
        }
        let accounts: Vec<BankAccountProvider> = bap_dsl::bank_account_providers.load(connection).unwrap();

        let report = block_on(sync_accounts(connection, Path::new("unused"), &accounts));

        assert_eq!(report.needs_confirmation, ["FIN_API:7"]);
        assert_eq!(report.messages.len(), 2, "{:?}", report.messages);
        assert!(report.messages[0].contains("HTTP 500"), "{:?}", report.messages);
        assert!(report.messages[1].contains("Reconfirm"), "{:?}", report.messages);
        assert!(!report.messages.concat().contains("-token"), "{:?}", report.messages);
        assert_eq!(transaction_count(connection), 1, "the second account is synced although the first one failed");
        let synced: Vec<bool> =
            bap_dsl::bank_account_providers.select(bap_dsl::last_synced_at.is_not_null()).load(connection).unwrap();
        assert_eq!(synced, [false, true]);
        let config: String = providers_dsl::providers.select(providers_dsl::config_json).first(connection).unwrap();
        assert_eq!(config, r#"{"environment":"sandbox","refresh_token":"new-token","user":"erika"}"#);
        let sign_ins = server.requests().iter().filter(|request| request.contains("access_token")).count();
        assert_eq!(sign_ins, 1, "one sign-in serves all accounts");
    }

    #[test]
    fn equal_payments_on_one_day_are_kept_when_ids_differ() {
        let connection = &mut test_connection();
        let (provider, account) = (add_provider(connection, "Rentablo"), add_account(connection, "Giro"));
        let incoming = [
            with_id(payment(account, -350, Some(OWN_IBAN), None), "1"),
            with_id(payment(account, -350, Some(OWN_IBAN), None), "2"),
            with_id(payment(account, -999, Some(OWN_IBAN), Some(SHOP_IBAN)), "3"),
            with_id(payment(account, -999, Some(OWN_IBAN), Some(SHOP_IBAN)), "4"),
        ];

        save_transactions(connection, &incoming, provider, account).unwrap();
        assert_eq!(transaction_count(connection), 4);

        save_transactions(connection, &incoming, provider, account).unwrap();
        assert_eq!(transaction_count(connection), 4, "a second sync must not duplicate anything");
    }

    #[test]
    fn equal_payments_without_any_iban_in_two_accounts_are_kept() {
        let connection = &mut test_connection();
        let (csv, rentablo) = (add_provider(connection, "LocalCSV"), add_provider(connection, "Rentablo"));
        let (giro, card) = (add_account(connection, "Giro"), add_account(connection, "Card"));

        save_transactions(connection, &[without_id(payment(giro, -1000, None, None))], csv, giro).unwrap();
        save_transactions(connection, &[with_id(payment(card, -1000, None, None), "1")], rentablo, card).unwrap();

        assert_eq!(transaction_count(connection), 2);
    }

    #[test]
    fn payment_known_from_another_provider_is_linked_once() {
        let connection = &mut test_connection();
        let (csv, rentablo) = (add_provider(connection, "LocalCSV"), add_provider(connection, "Rentablo"));
        let csv_account = add_account_with_iban(connection, "CSV", Some(OWN_IBAN));
        let account = add_account_with_iban(connection, "Giro", Some(OWN_IBAN));
        // CSV and MTA files always name the own account as debtor, even for incoming money.
        save_transactions(connection, &[without_id(payment(csv_account, 4500, Some(OWN_IBAN), Some(SHOP_IBAN)))], csv, csv_account)
            .unwrap();

        let incoming = [
            with_id(payment(account, 4500, Some(SHOP_IBAN), Some(OWN_IBAN)), "1"),
            with_id(payment(account, 4500, Some(SHOP_IBAN), Some(OWN_IBAN)), "2"),
        ];
        save_transactions(connection, &incoming, rentablo, account).unwrap();

        assert_eq!(transaction_count(connection), 2, "the first matches the CSV entry, the second is a new payment");
    }

    #[test]
    fn providers_without_ids_keep_matching_by_content() {
        let connection = &mut test_connection();
        let (provider, account) = (add_provider(connection, "LocalCSV"), add_account(connection, "Giro"));
        let incoming = [without_id(payment(account, -350, Some(OWN_IBAN), Some(SHOP_IBAN)))];

        save_transactions(connection, &incoming, provider, account).unwrap();
        save_transactions(connection, &incoming, provider, account).unwrap();

        assert_eq!(transaction_count(connection), 1);
    }

    #[test]
    fn reconnected_account_without_ids_does_not_repeat_payments() {
        let connection = &mut test_connection();
        let provider = add_provider(connection, "GoCardless");
        let (old, new) = (add_account(connection, "GoCardless"), add_account(connection, "GoCardless"));

        save_transactions(connection, &[without_id(payment(old, -350, None, None))], provider, old).unwrap();
        save_transactions(connection, &[without_id(payment(new, -350, None, None))], provider, new).unwrap();

        assert_eq!(transaction_count(connection), 1);
    }

    /// Two own accounts that send each other 500 on the same day, which are four transactions.
    fn save_transfers_back_and_forth(ibans_known: bool, own_is_debtor: [bool; 2], second_has_ids: bool) -> i64 {
        let connection = &mut test_connection();
        let (a, b) = (Some("DE00A"), Some("DE00B"));
        let sides = |own, other, amount: i32, own_is_debtor: bool| {
            if own_is_debtor || amount < 0 { (own, other) } else { (other, own) }
        };
        let first_provider = add_provider(connection, "First");
        let second_provider = if second_has_ids { add_provider(connection, "Rentablo") } else { first_provider };
        let first = add_account_with_iban(connection, "A", a.filter(|_| ibans_known));
        let second = add_account_with_iban(connection, "B", b.filter(|_| ibans_known));
        let of_first = [-500, 500].map(|amount| {
            let (debtor, creditor) = sides(a, b, amount, own_is_debtor[0]);
            without_id(payment(first, amount, debtor, creditor))
        });
        let of_second = [-500, 500].map(|amount| {
            let (debtor, creditor) = sides(b, a, amount, own_is_debtor[1]);
            let transaction = payment(second, amount, debtor, creditor);
            if second_has_ids { with_id(transaction, &amount.to_string()) } else { without_id(transaction) }
        });

        for _ in 0..2 {
            save_transactions(connection, &of_first, first_provider, first).unwrap();
            save_transactions(connection, &of_second, second_provider, second).unwrap();
        }
        transaction_count(connection)
    }

    #[test]
    fn transfers_back_and_forth_between_own_accounts_are_kept() {
        // Files name the own account as debtor, GoCardless and Rentablo name who pays.
        assert_eq!(save_transfers_back_and_forth(true, [true, true], false), 4, "two files");
        assert_eq!(save_transfers_back_and_forth(false, [true, true], false), 4, "two files, IBANs unknown");
        assert_eq!(save_transfers_back_and_forth(false, [false, false], false), 4, "GoCardless");
        assert_eq!(save_transfers_back_and_forth(true, [true, false], true), 4, "file and Rentablo");
        assert_eq!(save_transfers_back_and_forth(true, [false, false], true), 4, "Rentablo naming on both sides");
    }

    #[test]
    fn file_import_after_rentablo_adds_nothing_even_when_repeated() {
        let connection = &mut test_connection();
        let (csv, rentablo) = (add_provider(connection, "LocalCSV"), add_provider(connection, "Rentablo"));
        let csv_account = add_account_with_iban(connection, "CSV", Some("de00 own"));
        let account = add_account_with_iban(connection, "Giro", Some(OWN_IBAN));
        let incoming = [
            with_id(payment(account, 4500, Some(SHOP_IBAN), Some(OWN_IBAN)), "1"),
            with_id(payment(account, -350, Some(OWN_IBAN), None), "2"),
        ];
        save_transactions(connection, &incoming, rentablo, account).unwrap();

        let from_file = [
            without_id(payment(csv_account, 4500, Some(OWN_IBAN), Some(SHOP_IBAN))),
            without_id(payment(csv_account, -350, Some(OWN_IBAN), None)),
        ];
        for _ in 0..2 {
            save_transactions(connection, &from_file, csv, csv_account).unwrap();
            assert_eq!(transaction_count(connection), 2);
        }
    }

    #[test]
    fn mta_file_with_bank_code_and_account_number_is_recognised() {
        let connection = &mut test_connection();
        let (mta, rentablo) = (add_provider(connection, "LocalMTA"), add_provider(connection, "Rentablo"));
        let mta_account = add_account_with_iban(connection, "MTA", Some(OWN_IBAN));
        let account = add_account_with_iban(connection, "Giro", Some(OWN_IBAN));
        let from_file = [without_id(payment(mta_account, -350, Some("12345678/1111111111"), Some(SHOP_IBAN)))];
        save_transactions(connection, &from_file, mta, mta_account).unwrap();

        let incoming = [with_id(payment(account, -350, Some(OWN_IBAN), Some(SHOP_IBAN)), "1")];
        save_transactions(connection, &incoming, rentablo, account).unwrap();

        assert_eq!(transaction_count(connection), 1);
    }

    #[test]
    fn an_id_that_arrives_twice_is_stored_once() {
        let connection = &mut test_connection();
        let (provider, account) = (add_provider(connection, "Rentablo"), add_account(connection, "Giro"));
        let twice = [with_id(payment(account, -350, None, None), "1"), with_id(payment(account, -350, None, None), "1")];

        save_transactions(connection, &twice, provider, account).unwrap();

        assert_eq!(transaction_count(connection), 1);
    }

    #[test]
    fn account_that_comes_back_with_new_ids_is_linked_again() {
        for has_other_account in [false, true] {
            let connection = &mut test_connection();
            let (csv, rentablo) = (add_provider(connection, "LocalCSV"), add_provider(connection, "Rentablo"));
            let connect = |connection: &mut SqliteConnection, iban: &str, external_id: &str| {
                let account = add_account_with_iban(connection, "Giro", Some(iban));
                connect_account(connection, account, rentablo, external_id);
                account
            };
            if has_other_account {
                connect(connection, "DE00OTHER", "77");
            }
            let csv_account = add_account_with_iban(connection, "CSV", Some(OWN_IBAN));
            let same_payment = |account| payment(account, -350, Some(OWN_IBAN), Some(SHOP_IBAN));
            save_transactions(connection, &[without_id(same_payment(csv_account))], csv, csv_account).unwrap();

            for external_id in ["1", "901"] {
                let account = connect(connection, OWN_IBAN, external_id);
                save_transactions(connection, &[with_id(same_payment(account), external_id)], rentablo, account).unwrap();
                assert_eq!(transaction_count(connection), 1);
                crate::commands::delete_bank_account_internal(connection, account).unwrap();
            }
        }
    }
}
