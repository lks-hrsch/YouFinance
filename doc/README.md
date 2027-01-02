# YouFinance Feature Specifications

Welcome to the YouFinance documentation directory. This folder contains structured markdown specifications that outline requirements, database schemas, and external data parsing patterns for key backend features in the application.

## 📖 Feature Index

- **[Loading CSV Data into Database](./features/load-csv-data-into-database.md)**
  - Outlines the structural requirements and data mapping necessary to deserialize standard comma-separated German banking exports into normalized backend structures. Highlights expected standard columns and empty field coercion.

- **[Loading MTA (MT940) Data into Database](./features/load-mta-data-into-database.md)**
  - A highly detailed specification for parsing standard `.mta` / `MT940` formats. Includes structured details detailing parser mappings for (`:61:`, `:86:`) markers, block-level configurations, and subfield (`?2x`) continuity rules. Addresses critical structural variations such as multiple-transaction blocks and fragmented remittance concatenation logic.

- **[Loading Live Data via GoCardless into Database](./features/load-live-data-via-gocardless-into-database.md)**
  - Documents the GoCardless Bank Account Data API integration: two-phase bank connection flow (requisitions), authentication, transaction sync commands, field mapping, and deduplication strategy.

- **[Budget, Pots, Wealth and Goals](./features/budget-and-planning.md)**
  - What planning can answer, how to get a plan in, and how budget shares, transfers, the bills account, net worth and goals are calculated.

- **[Portfolio Breakdown](./features/portfolio-breakdown.md)**
  - Breaks funds down into single companies, to the cent. Describes where to get fund holdings, how they are read, and how companies are merged.

- **[Agent Access over MCP](./features/agent-access-over-mcp.md)**
  - The MCP server that gives an agent the same tools the app uses, including charts as images.

- **[Transactions and Recurring Payments](./features/recurring-payments.md)**
  - How transactions are imported without duplicates, how payments that come back are found and connected with the budget, and what is left until payday.

## 📝 Documenting New Features

When expanding YouFinance structures, please create a dedicated markdown document within the `features/` subdirectory and formally link it here to maintain an accessible, high-level project map.

## Database Schema

Providers.config_json is a JSON object that contains the configuration for the provider.

For LocalCSV provider, the config_json is:

```json
{
    "data_dir": "/path/to/data/dir"
}
```

For GoCardless provider, the config_json is:

```json
{
    "secret_id": "secret_id",
    "secret_key": "secret_key"
}
```

``` mermaid
erDiagram
    PROVIDERS ||--o{ BANK_ACCOUNT_PROVIDERS : connected_to
    BANK_ACCOUNTS ||--o{ BANK_ACCOUNT_PROVIDERS : linked_via
    BANK_ACCOUNTS ||--o{ TRANSACTIONS : owns

    TRANSACTIONS ||--o{ TRANSACTION_TAGS : tagged
    TAGS ||--o{ TRANSACTION_TAGS : classifies

    TRANSACTIONS ||--o{ TRANSACTION_PROVIDERS : sourced_from
    PROVIDERS ||--o{ TRANSACTION_PROVIDERS : imported_via

    BANK_ACCOUNTS ||--o| ACCOUNT_DETAILS : described_by
    BANK_ACCOUNTS ||--o{ ACCOUNT_BALANCES : worth
    BANK_ACCOUNTS ||--o{ POTS : holds
    BANK_ACCOUNTS ||--o{ POSITIONS : holds
    SECURITIES ||--o{ POSITIONS : held_as
    SECURITIES ||--o{ FUND_HOLDINGS : consists_of
    POTS |o..o{ BUDGET_ITEMS : "receives share of (by name)"
    TRANSACTIONS ||..o| TRANSACTION_DETAILS : described_by

    PROVIDERS {
        int id PK
        string name
        string config_json
        string created_at
        string updated_at
        string deleted_at
    }

    BANK_ACCOUNTS {
        int id PK
        string name
        string iban
        string bic
        string owner_name
        string currency_code
        string created_at
        string updated_at
        string deleted_at
    }

    BANK_ACCOUNT_PROVIDERS {
        int id PK
        int bank_account_id FK
        int provider_id FK
        string bank_connection_id
        string institution_id
        string external_account_id
        string last_synced_at
        string created_at
        string updated_at
        string deleted_at
    }

    TRANSACTIONS {
        int id PK
        int bank_account_id FK
        string booking_date
        string value_date
        string currency_code
        string booking_text
        string remittance_information
        string debtor_name
        string debtor_iban
        string debtor_bic
        string creditor_name
        string creditor_iban
        string creditor_bic
        string mandate_reference
        int amount_minor
        int balance_after_minor
        string created_at
        string updated_at
        string deleted_at
    }

    TAGS {
        int id PK
        string name
        string created_at
        string updated_at
        string deleted_at
    }

    TRANSACTION_TAGS {
        int transaction_id PK, FK
        int tag_id PK, FK
        string created_at
        string deleted_at
    }

    TRANSACTION_PROVIDERS {
        int transaction_id PK, FK
        int provider_id PK, FK
        string created_at
        string deleted_at
    }

    BUDGET_ITEMS {
        int id PK
        string name
        string kind
        string area
        string cost_type
        bool essential
        bigint amount_minor
        int interval_months
        string due_date
        double split_by
        string shared_with
        string debit
        int others_pay_days_after
        string paid_by
        string pot
        bool covered_by_emergency_fund
        string valid_from
        string valid_to
        int sort_order
        string note
        string payee
    }

    TRANSACTION_DETAILS {
        int transaction_id PK
        bool own_transfer
    }

    POTS {
        int id PK
        string name
        string group_name
        int bank_account_id FK
        bigint cap_minor
        string note
    }

    ACCOUNT_DETAILS {
        int bank_account_id PK, FK
        string kind
        string institution
        bool emergency_fund
        bool shared
        bool hidden
        double interest_rate
        bigint monthly_payment_minor
        string payment_from
        string note
    }

    ACCOUNT_BALANCES {
        int id PK
        int bank_account_id FK
        string date
        bigint balance_minor
        string source
    }

    SECURITIES {
        int id PK
        string isin
        string name
        string kind
        string country
        string sector
        string holdings_as_of
        string holdings_source
    }

    POSITIONS {
        int id PK
        int bank_account_id FK
        int security_id FK
        double quantity
        bigint value_minor
        string as_of
        bool emergency_fund
    }

    FUND_HOLDINGS {
        int id PK
        int security_id FK
        string isin
        string name
        string ticker
        double weight
        string country
        string sector
        string asset_class
    }

    ASSETS {
        int id PK
        string name
        string group_name
        bigint value_minor
        double yearly_loss_rate
        string as_of
        string note
    }

    GOALS {
        int id PK
        string kind
        int position
        string text
        string metric
        double target
        string due_date
        string reached_at
        string note
    }

    TAX_ALLOWANCES {
        int id PK
        int year
        string institution
        bigint granted_minor
        bigint used_minor
        string as_of
        string note
    }

    EVALUATIONS {
        string key PK
        string title
        string status
        string as_of
        string period_from
        string period_to
        string figures_json
        string note
    }

    PLANNING_SETTINGS {
        string key PK
        string value_json
    }
```

### TRANSACTION_PROVIDERS Table

The `TRANSACTION_PROVIDERS` table links each imported transaction to the provider that sourced it. This enables tracking of transaction lineage and supports reconciliation workflows where transactions from different providers (e.g., CSV imports, GoCardless API, MTA files) may be cross-referenced. When a transaction is imported from any provider, a corresponding row must be inserted into `TRANSACTION_PROVIDERS` with the transaction ID and provider ID.

### Schema Constraints and Notes

- **UNIQUE Constraint**: The `TRANSACTIONS` table has a UNIQUE constraint on (bank_account_id, booking_date, amount_minor, currency_code, debtor_iban, creditor_iban) to prevent duplicate transactions from being imported multiple times.
- **Soft Deletes**: The `deleted_at` field is present in all tables but is currently scaffolded and not yet activated. In the future, this will enable soft deletion (marking records as deleted without removing them) for audit and recovery purposes.
- **Amount Storage**: Monetary amounts of transactions are stored as `int` (32-bit integer) in minor units (e.g., cents for EUR). This supports values up to ±21.4 million EUR, which is appropriate for personal finance applications.
- **Planning Tables**: Amounts are stored as `bigint` in minor units. See [Budget, Pots, Wealth and Goals](./features/budget-and-planning.md).
