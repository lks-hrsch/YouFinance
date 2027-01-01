//! Signing in to Rentablo, connecting banks through it, and adding their accounts.

use std::collections::HashSet;

use diesel::{
    ExpressionMethods,
    OptionalExtension,
    QueryDsl,
    RunQueryDsl,
    SqliteConnection,
};
use tauri::{
    AppHandle,
    Emitter,
    Manager,
    State,
};
use tauri_plugin_log::log::{
    debug,
    error,
};
use tokio::sync::Mutex;

use crate::{
    banking::{
        providers::{
            rentablo::{
                structs::{
                    RentabloAccount,
                    RentabloConfig,
                    RentabloEnvironment,
                },
                Rentablo,
            },
            store_config,
            BankingProviders,
            ProviderInstance,
            RENTABLO_TOKEN_IN_USE,
        },
        redirect::RentabloRedirect,
        utils::none_if_empty,
    },
    database::DatabaseState,
    model::*,
};

const REDIRECT: &str = "http://localhost:8888";

/// Signs in once, stores the token and adds all accounts that are already connected at Rentablo.
/// Returns how many accounts were added.
#[tauri::command]
pub async fn sign_in_to_rentablo(
    database_state: State<'_, Mutex<DatabaseState>>,
    environment: RentabloEnvironment,
    email: String,
    password: String,
) -> Result<usize, String> {
    debug!("commands::bank_connections::sign_in_to_rentablo");
    let connection = &mut database_state.lock().await.connection();
    check_environment(connection, environment)?;

    let rentablo = Rentablo::sign_in(environment, email.trim(), &password)
        .await
        .map_err(|e| e.to_string())?;
    let config = RentabloConfig {
        environment,
        refresh_token: rentablo.refresh_token().into(),
        user: Some(rentablo.username().unwrap_or(email.trim()).to_lowercase()),
    };
    check_user(connection, &config)?;
    let provider_id = {
        // A sync that is just renewing the old token must not overwrite the new one.
        let _guard = RENTABLO_TOKEN_IN_USE.lock().await;
        store_sign_in(connection, &config)?
    };

    let accounts = rentablo.cash_accounts(None).await.map_err(|e| format!("Signed in, but: {}", e))?;
    import_accounts(connection, provider_id, &accounts)
}

#[tauri::command]
pub async fn search_rentablo_banks(
    app_handle: AppHandle,
    database_state: State<'_, Mutex<DatabaseState>>,
    query: String,
) -> Result<Vec<BankInfo>, String> {
    debug!("commands::bank_connections::search_rentablo_banks");
    let connection = &mut database_state.lock().await.connection();
    let rentablo = connect(&app_handle, connection).await?;
    rentablo.search_banks(&query).await.map_err(|e| e.to_string())
}

/// Returns the link to the web form where the user renews the bank's permission.
#[tauri::command]
pub async fn confirm_rentablo_connection(
    app_handle: AppHandle,
    database_state: State<'_, Mutex<DatabaseState>>,
    bank_connection_id: String,
) -> Result<String, String> {
    debug!("commands::bank_connections::confirm_rentablo_connection");
    let connection = &mut database_state.lock().await.connection();
    let rentablo = connect(&app_handle, connection).await?;
    rentablo
        .confirm_again(REDIRECT, bank_connection_id.parse()?)
        .await
        .map_err(|e| e.to_string())
}

/// Takes over when the browser returns from the web form, and tells the user interface about it.
pub async fn finish_rentablo_web_form(app_handle: AppHandle, redirect: RentabloRedirect) {
    let bank_connection_ids: Vec<String> = redirect.connections.iter().map(ToString::to_string).collect();
    let emit = |status, message| {
        let event = BankConnectionEvent { status, is_update: redirect.is_update, bank_connection_ids: bank_connection_ids.clone(), message };
        if let Err(e) = app_handle.emit("rentablo-connection", event) {
            error!("failed to emit rentablo-connection: {}", e);
        }
    };
    if redirect.connections.is_empty() {
        emit(BankConnectionStatus::Cancelled, None);
        return;
    }

    emit(BankConnectionStatus::Importing, None);
    match import_connections(&app_handle, &redirect).await {
        Ok(()) => emit(BankConnectionStatus::Finished, None),
        Err(message) => emit(BankConnectionStatus::Failed, Some(message)),
    }
}

async fn import_connections(app_handle: &AppHandle, redirect: &RentabloRedirect) -> Result<(), String> {
    let database_state = app_handle.state::<Mutex<DatabaseState>>();
    let connection = &mut database_state.lock().await.connection();
    let rentablo = connect(app_handle, connection).await?;

    for bank_connection in &redirect.connections {
        rentablo.wait_until_imported(*bank_connection).await.map_err(|e| e.to_string())?;
    }
    // After a renewed permission, do not bring back accounts that the user removed here.
    if !redirect.is_update {
        let accounts = rentablo.cash_accounts(Some(&redirect.connections)).await.map_err(|e| e.to_string())?;
        if accounts.is_empty() {
            return Err("The bank is connected, but it has no cash account. Securities accounts are not supported yet.".into());
        }
        let provider_id = find_provider(connection)?.ok_or("The Rentablo provider was deleted in the meantime.")?;
        import_accounts(connection, provider_id, &accounts)?;
    }
    Ok(())
}

async fn connect(app_handle: &AppHandle, connection: &mut SqliteConnection) -> Result<Rentablo, String> {
    let app_data_dir = app_handle.path().app_data_dir().map_err(|e| e.to_string())?;
    match BankingProviders::Rentablo.connect_provider(connection, app_data_dir).await? {
        ProviderInstance::Rentablo(rentablo) => Ok(rentablo),
        _ => unreachable!("BankingProviders::Rentablo connects to Rentablo"),
    }
}

fn find_provider(connection: &mut SqliteConnection) -> Result<Option<i32>, String> {
    use crate::schema::providers::dsl;

    dsl::providers
        .filter(dsl::name.eq(BankingProviders::Rentablo.to_string()))
        .select(dsl::id)
        .first(connection)
        .optional()
        .map_err(|e| format!("Error loading provider: {}", e))
}

/// The stored sign-in, if accounts depend on it.
fn sign_in_of_stored_accounts(connection: &mut SqliteConnection) -> Result<Option<RentabloConfig>, String> {
    use crate::schema::{
        bank_account_providers::dsl as bap_dsl,
        providers::dsl as providers_dsl,
    };

    let Some(provider_id) = find_provider(connection)? else { return Ok(None) };
    let config_json: String = providers_dsl::providers
        .filter(providers_dsl::id.eq(provider_id))
        .select(providers_dsl::config_json)
        .first(connection)
        .map_err(|e| format!("Error loading provider: {}", e))?;
    let has_accounts = diesel::select(diesel::dsl::exists(
        bap_dsl::bank_account_providers.filter(bap_dsl::provider_id.eq(provider_id)),
    ))
    .get_result::<bool>(connection)
    .map_err(|e| format!("Error loading accounts: {}", e))?;
    Ok(serde_json::from_str(&config_json).ok().filter(|_| has_accounts))
}

/// The stored accounts belong to one system, their ids mean something else in the other one.
fn check_environment(connection: &mut SqliteConnection, environment: RentabloEnvironment) -> Result<(), String> {
    match sign_in_of_stored_accounts(connection)? {
        Some(stored) if stored.environment != environment => {
            Err("Your accounts come from the other Rentablo system. Delete the Rentablo provider first.".into())
        }
        _ => Ok(()),
    }
}

/// Another user cannot read the stored accounts, so their sign-in must not replace this one.
fn check_user(connection: &mut SqliteConnection, new: &RentabloConfig) -> Result<(), String> {
    match sign_in_of_stored_accounts(connection)?.and_then(|stored| stored.user) {
        Some(stored) if new.user.as_ref() != Some(&stored) => Err(format!(
            "Your accounts belong to the Rentablo user {}. To use another one, delete the Rentablo provider first. This also deletes its transactions.",
            stored
        )),
        _ => Ok(()),
    }
}

/// Creates the provider, or replaces the token of an earlier sign-in. Returns the provider's id.
fn store_sign_in(connection: &mut SqliteConnection, config: &RentabloConfig) -> Result<i32, String> {
    use crate::schema::providers::dsl;

    if let Some(provider_id) = find_provider(connection)? {
        store_config(connection, provider_id, config)?;
        return Ok(provider_id);
    }
    diesel::insert_into(dsl::providers)
        .values(&NewProvider {
            name: BankingProviders::Rentablo.to_string(),
            config_json: serde_json::to_string(config).map_err(|e| e.to_string())?,
        })
        .execute(connection)
        .map_err(|e| format!("Error saving new provider: {}", e))?;
    find_provider(connection)?.ok_or_else(|| "Error saving new provider".into())
}

/// Adds the accounts that are not in the app yet, and updates the bank connection of the others.
/// Returns how many were added.
fn import_accounts(
    connection: &mut SqliteConnection,
    provider_id: i32,
    accounts: &[RentabloAccount],
) -> Result<usize, String> {
    use crate::schema::{
        bank_account_providers::dsl as bap_dsl,
        bank_accounts::dsl as accounts_dsl,
    };

    connection
        .immediate_transaction(|connection| {
            let known: HashSet<Option<String>> = bap_dsl::bank_account_providers
                .filter(bap_dsl::provider_id.eq(provider_id))
                .select(bap_dsl::external_account_id)
                .load(connection)?
                .into_iter()
                .collect();

            let mut added = 0;
            for account in accounts {
                let external_id = Some(account.id.to_string());
                let Some(bank_connection) = account.connection() else { continue };
                let bank_name = none_if_empty(account.bank_name.clone());
                if known.contains(&external_id) {
                    // The bank may have been connected again in the meantime.
                    diesel::update(
                        bap_dsl::bank_account_providers
                            .filter(bap_dsl::provider_id.eq(provider_id))
                            .filter(bap_dsl::external_account_id.eq(&external_id)),
                    )
                    .set(bap_dsl::bank_connection_id.eq(bank_connection.to_string()))
                    .execute(connection)?;
                    continue;
                }
                diesel::insert_into(accounts_dsl::bank_accounts)
                    .values(&NewBankAccount {
                        name: none_if_empty(Some(account.name.clone()))
                            .or_else(|| bank_name.clone())
                            .unwrap_or_else(|| BankingProviders::Rentablo.to_string()),
                        iban: none_if_empty(account.iban.clone()),
                        bic: none_if_empty(account.bank_code.clone()),
                        owner_name: none_if_empty(account.account_holder_name.clone()),
                        currency_code: Some(account.currency.clone()),
                    })
                    .execute(connection)?;
                let bank_account_id: i32 = accounts_dsl::bank_accounts
                    .select(accounts_dsl::id)
                    .order(accounts_dsl::id.desc())
                    .first(connection)?;
                diesel::insert_into(bap_dsl::bank_account_providers)
                    .values(&NewBankAccountProvider {
                        bank_account_id,
                        provider_id,
                        bank_connection_id: bank_connection.to_string(),
                        institution_id: bank_name,
                        external_account_id: external_id,
                        last_synced_at: None,
                    })
                    .execute(connection)?;
                added += 1;
            }
            Ok(added)
        })
        .map_err(|e: diesel::result::Error| format!("Error saving accounts: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        banking::providers::rentablo::structs::ConnectionType,
        database::test_connection,
    };

    fn config(environment: RentabloEnvironment, token: &str) -> RentabloConfig {
        RentabloConfig { environment, refresh_token: token.into(), user: None }
    }

    fn account(id: i64, name: &str) -> RentabloAccount {
        RentabloAccount {
            id,
            kind: "02_cash".into(),
            name: name.into(),
            currency: "EUR".into(),
            iban: Some(format!("DE00OWN{id}")),
            bank_code: Some("TESTDEFF".into()),
            bank_name: Some("Testbank".into()),
            account_holder_name: Some(" ".into()),
            bank_connection_id: Some(7),
            bank_connection_type: Some(ConnectionType::FinApi),
        }
    }

    fn stored_accounts(connection: &mut SqliteConnection) -> Vec<(BankAccount, BankAccountProvider)> {
        use crate::schema::{
            bank_account_providers,
            bank_accounts,
        };
        bank_accounts::table.inner_join(bank_account_providers::table).order(bank_accounts::id).load(connection).unwrap()
    }

    #[test]
    fn accounts_arrive_with_their_details_and_only_once() {
        let connection = &mut test_connection();
        let provider = store_sign_in(connection, &config(RentabloEnvironment::Sandbox, "t")).unwrap();

        assert_eq!(import_accounts(connection, provider, &[account(1, "Girokonto"), account(2, " ")]), Ok(2));
        assert_eq!(import_accounts(connection, provider, &[account(1, "Girokonto"), account(3, "Tagesgeld")]), Ok(1));

        let stored = stored_accounts(connection);
        let names: Vec<_> = stored.iter().map(|(account, _)| account.name.as_str()).collect();
        assert_eq!(names, ["Girokonto", "Testbank", "Tagesgeld"]);
        let (first, link) = &stored[0];
        assert_eq!(first.iban.as_deref(), Some("DE00OWN1"));
        assert_eq!(first.bic.as_deref(), Some("TESTDEFF"));
        assert_eq!(first.owner_name, None);
        assert_eq!(first.currency_code.as_deref(), Some("EUR"));
        assert_eq!(link.bank_connection_id, "FIN_API:7");
        assert_eq!(link.external_account_id.as_deref(), Some("1"));
    }

    #[test]
    fn signing_in_again_replaces_the_token() {
        let connection = &mut test_connection();
        let first = store_sign_in(connection, &config(RentabloEnvironment::Sandbox, "old")).unwrap();
        let second = store_sign_in(connection, &config(RentabloEnvironment::Sandbox, "new")).unwrap();

        assert_eq!(first, second);
        let stored: Vec<String> =
            crate::schema::providers::table.select(crate::schema::providers::config_json).load(connection).unwrap();
        assert_eq!(stored, [r#"{"environment":"sandbox","refresh_token":"new"}"#]);
    }

    #[test]
    fn the_system_cannot_change_under_existing_accounts() {
        let connection = &mut test_connection();
        assert!(check_environment(connection, RentabloEnvironment::Production).is_ok());
        let provider = store_sign_in(connection, &config(RentabloEnvironment::Sandbox, "t")).unwrap();
        assert!(check_environment(connection, RentabloEnvironment::Production).is_ok());

        import_accounts(connection, provider, &[account(1, "Girokonto")]).unwrap();
        assert!(check_environment(connection, RentabloEnvironment::Production).is_err());
        assert!(check_environment(connection, RentabloEnvironment::Sandbox).is_ok());
    }

    #[test]
    fn a_restored_bank_connection_replaces_the_old_one() {
        let connection = &mut test_connection();
        let provider = store_sign_in(connection, &config(RentabloEnvironment::Sandbox, "t")).unwrap();
        import_accounts(connection, provider, &[account(1, "Girokonto")]).unwrap();

        let restored = RentabloAccount { bank_connection_id: Some(8), ..account(1, "Girokonto") };
        assert_eq!(import_accounts(connection, provider, &[restored]), Ok(0));

        let stored = stored_accounts(connection);
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].1.bank_connection_id, "FIN_API:8");
    }

    #[test]
    fn another_user_cannot_take_over_existing_accounts() {
        let connection = &mut test_connection();
        let of = |user: &str| RentabloConfig {
            user: Some(user.into()),
            ..config(RentabloEnvironment::Sandbox, "t")
        };
        assert!(check_user(connection, &of("erika")).is_ok());
        let provider = store_sign_in(connection, &of("erika")).unwrap();
        assert!(check_user(connection, &of("max")).is_ok(), "nothing is stored yet");

        import_accounts(connection, provider, &[account(1, "Girokonto")]).unwrap();
        assert!(check_user(connection, &of("erika")).is_ok());
        assert!(check_user(connection, &of("max")).is_err());

        store_sign_in(connection, &config(RentabloEnvironment::Sandbox, "t")).unwrap();
        assert!(check_user(connection, &of("max")).is_ok(), "an older sign-in does not name its user");
    }
}
