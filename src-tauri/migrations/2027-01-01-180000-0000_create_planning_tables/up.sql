-- Financial planning: budget, pots, account details and balances, securities with fund holdings, assets, goals.
-- Money is stored in minor units (cents). Dates are ISO text (YYYY-MM-DD).

CREATE TABLE budget_items (
    id                         INTEGER PRIMARY KEY AUTOINCREMENT,
    name                       TEXT    NOT NULL,
    kind                       TEXT    NOT NULL CHECK (kind IN ('income', 'expense', 'saving')),
    area                       TEXT    NOT NULL,                     -- area of life: housing, mobility, pets, ...
    cost_type                  TEXT    CHECK (cost_type IN ('fixed', 'variable', 'security')),
    essential                  BOOLEAN NOT NULL DEFAULT 1,           -- 0 = could be cut
    amount_minor               BIGINT  NOT NULL CHECK (amount_minor >= 0), -- invoice amount per interval, before splitting
    interval_months            INTEGER NOT NULL DEFAULT 1 CHECK (interval_months >= 1),
    due_date                   TEXT,                                 -- any known due date; repeats every interval
    split_by                   DOUBLE  NOT NULL DEFAULT 1 CHECK (split_by >= 1),
    shared_with                TEXT,
    debit                      TEXT    CHECK (debit IN ('full', 'share')), -- split items: what leaves my account
    others_pay_days_after      INTEGER,                              -- split items debited in full: others pay me back after n days
    paid_by                    TEXT,                                 -- somebody else pays: not part of my budget
    pot                        TEXT,                                 -- sub-account that gets the monthly share
    covered_by_emergency_fund  BOOLEAN NOT NULL DEFAULT 0,
    valid_from                 TEXT,
    valid_to                   TEXT,
    sort_order                 INTEGER NOT NULL DEFAULT 0,
    note                       TEXT,
    created_at                 TEXT    NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE pots (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    name             TEXT    NOT NULL UNIQUE,
    group_name       TEXT,                                            -- pots that get one common transfer
    bank_account_id  INTEGER REFERENCES bank_accounts(id) ON DELETE SET NULL,
    cap_minor        BIGINT,                                          -- stop filling at this balance
    note             TEXT,
    created_at       TEXT    NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE account_details (
    bank_account_id        INTEGER PRIMARY KEY NOT NULL REFERENCES bank_accounts(id) ON DELETE CASCADE,
    kind                   TEXT    NOT NULL CHECK (kind IN ('checking', 'savings', 'money_market', 'depot', 'p2p', 'crypto', 'cash', 'loan', 'other')),
    institution            TEXT,
    emergency_fund         BOOLEAN NOT NULL DEFAULT 0,
    shared                 BOOLEAN NOT NULL DEFAULT 0,                -- joint account: shown, never counted as mine
    hidden                 BOOLEAN NOT NULL DEFAULT 0,
    interest_rate          DOUBLE,                                    -- per year, 0.02 = 2 %
    monthly_payment_minor  BIGINT,                                    -- loans
    payment_from           TEXT,                                      -- loans: first payment
    note                   TEXT
);

CREATE TABLE account_balances (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    bank_account_id  INTEGER NOT NULL REFERENCES bank_accounts(id) ON DELETE CASCADE,
    date             TEXT    NOT NULL,
    balance_minor    BIGINT  NOT NULL,                                -- debts are negative
    source           TEXT    NOT NULL DEFAULT 'manual',
    created_at       TEXT    NOT NULL DEFAULT (datetime('now')),
    UNIQUE (bank_account_id, date)
);

CREATE TABLE securities (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    isin        TEXT    UNIQUE,
    name        TEXT    NOT NULL,
    kind        TEXT    NOT NULL CHECK (kind IN ('stock', 'fund', 'bond', 'money_market', 'commodity', 'crypto', 'cash', 'other')),
    country     TEXT,
    sector      TEXT,
    holdings_as_of   TEXT,                                            -- funds: date of the imported fund_holdings
    holdings_source  TEXT,                                            -- funds: where they come from
    created_at  TEXT    NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE positions (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    bank_account_id  INTEGER NOT NULL REFERENCES bank_accounts(id) ON DELETE CASCADE,
    security_id      INTEGER NOT NULL REFERENCES securities(id) ON DELETE CASCADE,
    quantity         DOUBLE,
    value_minor      BIGINT  NOT NULL,
    as_of            TEXT    NOT NULL,
    emergency_fund   BOOLEAN NOT NULL DEFAULT 0,                      -- counts for the emergency fund, e.g. a money market fund
    created_at       TEXT    NOT NULL DEFAULT (datetime('now')),
    UNIQUE (bank_account_id, security_id)
);

-- What a fund consists of, as published by its issuer. One set per fund; an import replaces it.
CREATE TABLE fund_holdings (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    security_id  INTEGER NOT NULL REFERENCES securities(id) ON DELETE CASCADE,
    isin         TEXT,
    name         TEXT    NOT NULL,
    ticker       TEXT,
    weight       DOUBLE  NOT NULL,                                    -- 0.05 = 5 %
    country      TEXT,
    sector       TEXT,
    asset_class  TEXT
);
CREATE INDEX idx_fund_holdings_security_id ON fund_holdings(security_id);

CREATE TABLE assets (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    name              TEXT    NOT NULL,
    group_name        TEXT    NOT NULL,                               -- cars, tech, furniture, ...
    value_minor       BIGINT  NOT NULL,
    yearly_loss_rate  DOUBLE  NOT NULL DEFAULT 0,
    as_of             TEXT    NOT NULL,
    note              TEXT
);

CREATE TABLE goals (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    kind        TEXT    NOT NULL CHECK (kind IN ('step', 'yearly', 'milestone')),
    position    INTEGER,
    text        TEXT    NOT NULL,
    metric      TEXT    CHECK (metric IN ('portfolio', 'net_worth', 'emergency_fund', 'emergency_fund_months', 'debts')),
    target      DOUBLE,                                               -- euros, or months for emergency_fund_months
    due_date    TEXT,
    reached_at  TEXT,
    note        TEXT
);

CREATE TABLE planning_settings (
    key         TEXT PRIMARY KEY NOT NULL,
    value_json  TEXT NOT NULL
);

-- German saver's allowance (Freistellungsauftrag) per bank and year
CREATE TABLE tax_allowances (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    year           INTEGER NOT NULL,
    institution    TEXT    NOT NULL,
    granted_minor  BIGINT,
    used_minor     BIGINT,
    as_of          TEXT,
    note           TEXT,
    UNIQUE (year, institution)
);

-- Results computed elsewhere (e.g. by the agent), kept so that chat and app show the same figures
CREATE TABLE evaluations (
    key           TEXT PRIMARY KEY NOT NULL,
    title         TEXT NOT NULL,
    status        TEXT,
    as_of         TEXT NOT NULL,
    period_from   TEXT,
    period_to     TEXT,
    figures_json  TEXT NOT NULL DEFAULT '[]',                         -- [{"label": "...", "amount": 12.34}]
    note          TEXT
);
