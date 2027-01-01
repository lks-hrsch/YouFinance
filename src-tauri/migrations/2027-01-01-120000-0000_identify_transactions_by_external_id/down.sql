-- Revert: restore the UNIQUE constraint. Payments that it forbids are dropped.
PRAGMA foreign_keys = OFF;

DROP INDEX idx_transaction_providers_external_id;
ALTER TABLE transaction_providers DROP COLUMN external_id;

CREATE TABLE transactions_new (
    id                     INTEGER PRIMARY KEY AUTOINCREMENT,
    booking_text           TEXT    NOT NULL DEFAULT '',
    debtor_name            TEXT,
    debtor_iban            TEXT,
    debtor_bic             TEXT,
    creditor_name          TEXT,
    creditor_iban          TEXT,
    creditor_bic           TEXT,
    amount_minor           INTEGER NOT NULL,
    currency_code          TEXT    NOT NULL,
    booking_date           TEXT    NOT NULL,
    value_date             TEXT,
    balance_after_minor    INTEGER,
    mandate_reference      TEXT,
    remittance_information TEXT,
    bank_account_id        INTEGER NOT NULL,
    created_at             TEXT    NOT NULL DEFAULT (datetime('now')),
    updated_at             TEXT    NOT NULL DEFAULT (datetime('now')),
    deleted_at             TEXT,
    FOREIGN KEY (bank_account_id) REFERENCES bank_accounts(id),
    UNIQUE (booking_date, amount_minor, debtor_iban, creditor_iban)
);

INSERT OR IGNORE INTO transactions_new (id, booking_text, debtor_name, debtor_iban, debtor_bic, creditor_name, creditor_iban, creditor_bic, amount_minor, currency_code, booking_date, value_date, balance_after_minor, mandate_reference, remittance_information, bank_account_id, created_at, updated_at, deleted_at)
SELECT id, booking_text, debtor_name, debtor_iban, debtor_bic, creditor_name, creditor_iban, creditor_bic, amount_minor, currency_code, booking_date, value_date, balance_after_minor, mandate_reference, remittance_information, bank_account_id, created_at, updated_at, deleted_at
FROM transactions
ORDER BY id;

DROP TABLE transactions;
ALTER TABLE transactions_new RENAME TO transactions;

DELETE FROM transaction_tags WHERE transaction_id NOT IN (SELECT id FROM transactions);
DELETE FROM transaction_providers WHERE transaction_id NOT IN (SELECT id FROM transactions);

CREATE INDEX idx_transactions_bank_account_id    ON transactions(bank_account_id);
CREATE INDEX idx_transactions_booking_date       ON transactions(booking_date);
CREATE INDEX idx_transactions_debtor_iban        ON transactions(debtor_iban);
CREATE INDEX idx_transactions_creditor_iban      ON transactions(creditor_iban);

PRAGMA foreign_keys = ON;
