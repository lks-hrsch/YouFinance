-- Identify transactions by the id that the provider gives them, where it has one.
-- The UNIQUE constraint on (date, amount, IBANs) has to go: it rejects a second, real
-- payment of the same amount to the same account on the same day.
PRAGMA foreign_keys = OFF;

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
    FOREIGN KEY (bank_account_id) REFERENCES bank_accounts(id)
);

INSERT INTO transactions_new (id, booking_text, debtor_name, debtor_iban, debtor_bic, creditor_name, creditor_iban, creditor_bic, amount_minor, currency_code, booking_date, value_date, balance_after_minor, mandate_reference, remittance_information, bank_account_id, created_at, updated_at, deleted_at)
SELECT id, booking_text, debtor_name, debtor_iban, debtor_bic, creditor_name, creditor_iban, creditor_bic, amount_minor, currency_code, booking_date, value_date, balance_after_minor, mandate_reference, remittance_information, bank_account_id, created_at, updated_at, deleted_at
FROM transactions;

DROP TABLE transactions;
ALTER TABLE transactions_new RENAME TO transactions;

CREATE INDEX idx_transactions_bank_account_id    ON transactions(bank_account_id);
CREATE INDEX idx_transactions_booking_date       ON transactions(booking_date, amount_minor);
CREATE INDEX idx_transactions_debtor_iban        ON transactions(debtor_iban);
CREATE INDEX idx_transactions_creditor_iban      ON transactions(creditor_iban);

ALTER TABLE transaction_providers ADD COLUMN external_id TEXT;
CREATE UNIQUE INDEX idx_transaction_providers_external_id
    ON transaction_providers(provider_id, external_id) WHERE external_id IS NOT NULL;

PRAGMA foreign_keys = ON;
