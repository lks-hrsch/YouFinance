//! Migrations must keep what is already stored.

use diesel::{
    connection::SimpleConnection,
    dsl::sql,
    migration::Migration,
    prelude::*,
    sql_types::BigInt,
    sqlite::SqliteConnection,
};
use diesel_migrations::{
    embed_migrations,
    EmbeddedMigrations,
    MigrationHarness,
};
use rstest::rstest;

const MIGRATIONS: EmbeddedMigrations = embed_migrations!();
const EXTERNAL_IDS: &str = "2027-01-01-120000-0000_identify_transactions_by_external_id";

/// Runs the migrations whose name is wanted, oldest first.
fn run(connection: &mut SqliteConnection, is_wanted: impl Fn(&str) -> bool) {
    for migration in connection.pending_migrations(MIGRATIONS).unwrap() {
        if is_wanted(&migration.name().to_string()) {
            connection.run_migration(&migration).unwrap();
        }
    }
}

fn count(connection: &mut SqliteConnection, from: &str) -> i64 {
    diesel::select(sql::<BigInt>(&format!("(SELECT count(*) FROM {from})")))
        .get_result(connection)
        .unwrap()
}

#[rstest]
#[case::in_order(|name: &str| name < EXTERNAL_IDS)]
#[case::after_newer_ones(|name: &str| name != EXTERNAL_IDS)]
fn stored_transactions_survive_the_removal_of_the_unique_constraint(#[case] ran_before: fn(&str) -> bool) {
    let mut connection = SqliteConnection::establish(":memory:").unwrap();
    run(&mut connection, ran_before);
    connection
        .batch_execute(
            "INSERT INTO providers (id, name, config_json) VALUES (1, 'LocalCSV', '{}');
             INSERT INTO bank_accounts (id, name) VALUES (1, 'Giro');
             INSERT INTO transactions (id, amount_minor, currency_code, booking_date, creditor_iban, bank_account_id)
                 VALUES (7, -350, 'EUR', '2026-12-01', 'DE00SHOP', 1);
             INSERT INTO transaction_providers (transaction_id, provider_id) VALUES (7, 1);
             INSERT INTO tags (id, name) VALUES (1, 'Food');
             INSERT INTO transaction_tags (transaction_id, tag_id) VALUES (7, 1);",
        )
        .unwrap();

    connection.run_pending_migrations(MIGRATIONS).unwrap();

    let complete = "transactions t
        JOIN transaction_providers p ON p.transaction_id = t.id AND p.external_id IS NULL
        JOIN transaction_tags g ON g.transaction_id = t.id
        WHERE t.id = 7 AND t.amount_minor = -350 AND t.creditor_iban = 'DE00SHOP'";
    assert_eq!(count(&mut connection, complete), 1);
}

#[test]
fn going_back_drops_only_what_the_unique_constraint_forbids() {
    let mut connection = SqliteConnection::establish(":memory:").unwrap();
    run(&mut connection, |name| name <= EXTERNAL_IDS);
    connection
        .batch_execute(
            "INSERT INTO providers (id, name, config_json) VALUES (1, 'Rentablo', '{}');
             INSERT INTO bank_accounts (id, name) VALUES (1, 'Giro');
             INSERT INTO transactions (id, amount_minor, currency_code, booking_date, debtor_iban, creditor_iban, bank_account_id)
                 VALUES (1, -350, 'EUR', '2026-12-01', 'DE00OWN', 'DE00SHOP', 1),
                        (2, -350, 'EUR', '2026-12-01', 'DE00OWN', 'DE00SHOP', 1),
                        (3, -999, 'EUR', '2026-12-01', 'DE00OWN', 'DE00SHOP', 1);
             INSERT INTO transaction_providers (transaction_id, provider_id, external_id)
                 VALUES (1, 1, 'a'), (2, 1, 'b'), (3, 1, 'c');",
        )
        .unwrap();

    connection.revert_last_migration(MIGRATIONS).unwrap();

    assert_eq!(count(&mut connection, "transactions WHERE id IN (1, 3)"), 2);
    assert_eq!(count(&mut connection, "transactions"), 2);
    assert_eq!(count(&mut connection, "transaction_providers"), 2);
}
