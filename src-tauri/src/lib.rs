pub mod banking;
mod commands;
mod database;
pub mod model;
pub mod schema;

use tauri::{Manager, Emitter};
use tauri_plugin_log::log::{info, error};
use tokio::sync::Mutex;

use crate::{
    banking::redirect::{
        parse_redirect,
        Redirect,
    },
    commands::*,
    database::DatabaseState,
};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(tauri_plugin_log::log::LevelFilter::Info)
                .build(),
        )
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            sync_all_accounts,
            sync_provider_accounts,
            sync_account,
            get_transactions,
            get_transactions_with_providers,
            get_banks_by_country_handler,
            connect_bank_account_phase_1,
            connect_bank_account_phase_2,
            disconnect_bank_account,
            get_banking_accounts,
            list_possible_banking_providers,
            get_banking_providers,
            add_banking_provider,
            update_banking_provider,
            delete_banking_provider,
            add_local_csv_account,
            add_local_mta_account,
            delete_bank_account,
            open_account_directory,
            sign_in_to_rentablo,
            search_rentablo_banks,
            confirm_rentablo_connection,
        ])
        .setup(|app| {
            let path_database = app.path().app_data_dir()?.join("database.sqlite");
            info!("Database initialized at {path_database:?}");
 
            let database_state = DatabaseState::new(path_database.clone());
            database_state.run_migrations();
            app.manage(Mutex::new(database_state));

            // Start a background listener for redirects after a bank was connected
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let listener = match tokio::net::TcpListener::bind("127.0.0.1:8888").await {
                    Ok(l) => l,
                    Err(e) => {
                        error!("Failed to bind redirect listener: {}", e);
                        return;
                    }
                };
                info!("Bank redirect listener started on 127.0.0.1:8888");

                loop {
                    if let Ok((mut socket, _)) = listener.accept().await {
                        let handle_clone = handle.clone();
                        tokio::spawn(async move {
                            let mut buffer = [0; 1024];
                            if let Ok(n) = tokio::io::AsyncReadExt::read(&mut socket, &mut buffer).await {
                                let request = String::from_utf8_lossy(&buffer[..n]);
                                let Some(redirect) = parse_redirect(&request) else { return };

                                let response = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n<html><body><h1>Back to YouFinance</h1><p>You can close this tab and return to the app.</p></body></html>";
                                let _ = tokio::io::AsyncWriteExt::write_all(&mut socket, response.as_bytes()).await;
                                drop(socket);

                                match redirect {
                                    Redirect::GoCardless { reference } => {
                                        info!("Captured GoCardless redirect with ref: {}", reference);
                                        let _ = handle_clone.emit("gocardless-redirect", reference);
                                    }
                                    Redirect::Rentablo(redirect) => {
                                        info!("Captured Rentablo redirect");
                                        finish_rentablo_web_form(handle_clone, redirect).await;
                                    }
                                }
                            }
                        });
                    }
                }
            });

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
