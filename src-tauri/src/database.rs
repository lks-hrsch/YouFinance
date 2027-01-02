use std::{
    fs,
    path::{
        Path,
        PathBuf,
    },
};

use diesel::{
    connection::SimpleConnection,
    prelude::*,
    sqlite::SqliteConnection,
};
use diesel_migrations::{
    embed_migrations,
    EmbeddedMigrations,
    MigrationHarness,
};
use tauri_plugin_log::log::{
    debug,
    info,
};

const MIGRATIONS: EmbeddedMigrations = embed_migrations!();

#[derive(Default)]
pub struct DatabaseState {
    path: PathBuf,
}

impl DatabaseState {
    pub fn new(path: PathBuf) -> Self {
        if !path.exists() {
            let db_dir = Path::new(&path).parent().unwrap();

            if !db_dir.exists() {
                fs::create_dir_all(db_dir).unwrap();
            }

            fs::File::create(&path).unwrap();
        }

        debug!("database path: {:?}", path);
        Self { path }
    }

    pub fn run_migrations(&self) {
        info!("Running database migrations...");
        // the app and agents may start at the same moment, only one of them migrates
        self.connection()
            .immediate_transaction(|connection| connection.run_pending_migrations(MIGRATIONS).map(|_| ()))
            .unwrap();
    }

    pub fn connection(&self) -> SqliteConnection {
        let mut connection = SqliteConnection::establish(self.path.to_str().unwrap()).unwrap();
        // Commands open their own connections, so wait for a parallel write instead of failing.
        connection.batch_execute("PRAGMA busy_timeout = 5000").unwrap();
        connection
    }
}

/// In-memory database with all migrations applied, for unit tests.
#[cfg(test)]
pub fn test_connection() -> SqliteConnection {
    let mut connection = SqliteConnection::establish(":memory:").unwrap();
    connection.run_pending_migrations(MIGRATIONS).unwrap();
    connection
}
