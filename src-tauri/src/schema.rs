// @generated automatically by Diesel CLI.

diesel::table! {
    account_balances (id) {
        id -> Integer,
        bank_account_id -> Integer,
        date -> Text,
        balance_minor -> BigInt,
        source -> Text,
        created_at -> Text,
    }
}

diesel::table! {
    account_details (bank_account_id) {
        bank_account_id -> Integer,
        kind -> Text,
        institution -> Nullable<Text>,
        emergency_fund -> Bool,
        shared -> Bool,
        hidden -> Bool,
        interest_rate -> Nullable<Double>,
        monthly_payment_minor -> Nullable<BigInt>,
        payment_from -> Nullable<Text>,
        note -> Nullable<Text>,
    }
}

diesel::table! {
    assets (id) {
        id -> Integer,
        name -> Text,
        group_name -> Text,
        value_minor -> BigInt,
        yearly_loss_rate -> Double,
        as_of -> Text,
        note -> Nullable<Text>,
    }
}

diesel::table! {
    bank_account_providers (id) {
        id -> Integer,
        bank_account_id -> Integer,
        provider_id -> Integer,
        bank_connection_id -> Text,
        institution_id -> Nullable<Text>,
        external_account_id -> Nullable<Text>,
        last_synced_at -> Nullable<Text>,
        created_at -> Text,
        updated_at -> Text,
        deleted_at -> Nullable<Text>,
    }
}

diesel::table! {
    bank_accounts (id) {
        id -> Integer,
        name -> Text,
        iban -> Nullable<Text>,
        bic -> Nullable<Text>,
        owner_name -> Nullable<Text>,
        currency_code -> Nullable<Text>,
        created_at -> Text,
        updated_at -> Text,
        deleted_at -> Nullable<Text>,
    }
}

diesel::table! {
    budget_items (id) {
        id -> Integer,
        name -> Text,
        kind -> Text,
        area -> Text,
        cost_type -> Nullable<Text>,
        essential -> Bool,
        amount_minor -> BigInt,
        interval_months -> Integer,
        due_date -> Nullable<Text>,
        split_by -> Double,
        shared_with -> Nullable<Text>,
        debit -> Nullable<Text>,
        others_pay_days_after -> Nullable<Integer>,
        paid_by -> Nullable<Text>,
        pot -> Nullable<Text>,
        covered_by_emergency_fund -> Bool,
        valid_from -> Nullable<Text>,
        valid_to -> Nullable<Text>,
        sort_order -> Integer,
        note -> Nullable<Text>,
        created_at -> Text,
        payee -> Nullable<Text>,
    }
}

diesel::table! {
    evaluations (key) {
        key -> Text,
        title -> Text,
        status -> Nullable<Text>,
        as_of -> Text,
        period_from -> Nullable<Text>,
        period_to -> Nullable<Text>,
        figures_json -> Text,
        note -> Nullable<Text>,
    }
}

diesel::table! {
    fund_holdings (id) {
        id -> Integer,
        security_id -> Integer,
        isin -> Nullable<Text>,
        name -> Text,
        ticker -> Nullable<Text>,
        weight -> Double,
        country -> Nullable<Text>,
        sector -> Nullable<Text>,
        asset_class -> Nullable<Text>,
    }
}

diesel::table! {
    goals (id) {
        id -> Integer,
        kind -> Text,
        position -> Nullable<Integer>,
        text -> Text,
        metric -> Nullable<Text>,
        target -> Nullable<Double>,
        due_date -> Nullable<Text>,
        reached_at -> Nullable<Text>,
        note -> Nullable<Text>,
    }
}

diesel::table! {
    planning_settings (key) {
        key -> Text,
        value_json -> Text,
    }
}

diesel::table! {
    positions (id) {
        id -> Integer,
        bank_account_id -> Integer,
        security_id -> Integer,
        quantity -> Nullable<Double>,
        value_minor -> BigInt,
        as_of -> Text,
        emergency_fund -> Bool,
        created_at -> Text,
    }
}

diesel::table! {
    pots (id) {
        id -> Integer,
        name -> Text,
        group_name -> Nullable<Text>,
        bank_account_id -> Nullable<Integer>,
        cap_minor -> Nullable<BigInt>,
        note -> Nullable<Text>,
        created_at -> Text,
    }
}

diesel::table! {
    providers (id) {
        id -> Integer,
        name -> Text,
        config_json -> Text,
        created_at -> Text,
        updated_at -> Text,
        deleted_at -> Nullable<Text>,
    }
}

diesel::table! {
    securities (id) {
        id -> Integer,
        isin -> Nullable<Text>,
        name -> Text,
        kind -> Text,
        country -> Nullable<Text>,
        sector -> Nullable<Text>,
        holdings_as_of -> Nullable<Text>,
        holdings_source -> Nullable<Text>,
        created_at -> Text,
    }
}

diesel::table! {
    tags (id) {
        id -> Integer,
        name -> Text,
        created_at -> Text,
        updated_at -> Text,
        deleted_at -> Nullable<Text>,
    }
}

diesel::table! {
    tax_allowances (id) {
        id -> Integer,
        year -> Integer,
        institution -> Text,
        granted_minor -> Nullable<BigInt>,
        used_minor -> Nullable<BigInt>,
        as_of -> Nullable<Text>,
        note -> Nullable<Text>,
    }
}

diesel::table! {
    transaction_details (transaction_id) {
        transaction_id -> Integer,
        own_transfer -> Bool,
    }
}

diesel::table! {
    transaction_providers (transaction_id, provider_id) {
        transaction_id -> Integer,
        provider_id -> Integer,
        created_at -> Text,
        deleted_at -> Nullable<Text>,
    }
}

diesel::table! {
    transaction_tags (transaction_id, tag_id) {
        transaction_id -> Integer,
        tag_id -> Integer,
        created_at -> Text,
        deleted_at -> Nullable<Text>,
    }
}

diesel::table! {
    transactions (id) {
        id -> Integer,
        booking_text -> Text,
        debtor_name -> Nullable<Text>,
        debtor_iban -> Nullable<Text>,
        debtor_bic -> Nullable<Text>,
        creditor_name -> Nullable<Text>,
        creditor_iban -> Nullable<Text>,
        creditor_bic -> Nullable<Text>,
        amount_minor -> Integer,
        currency_code -> Text,
        booking_date -> Text,
        value_date -> Nullable<Text>,
        balance_after_minor -> Nullable<Integer>,
        mandate_reference -> Nullable<Text>,
        remittance_information -> Nullable<Text>,
        bank_account_id -> Integer,
        created_at -> Text,
        updated_at -> Text,
        deleted_at -> Nullable<Text>,
    }
}

diesel::joinable!(account_balances -> bank_accounts (bank_account_id));
diesel::joinable!(account_details -> bank_accounts (bank_account_id));
diesel::joinable!(bank_account_providers -> bank_accounts (bank_account_id));
diesel::joinable!(bank_account_providers -> providers (provider_id));
diesel::joinable!(fund_holdings -> securities (security_id));
diesel::joinable!(positions -> bank_accounts (bank_account_id));
diesel::joinable!(positions -> securities (security_id));
diesel::joinable!(pots -> bank_accounts (bank_account_id));
diesel::joinable!(transaction_providers -> providers (provider_id));
diesel::joinable!(transaction_providers -> transactions (transaction_id));
diesel::joinable!(transaction_tags -> tags (tag_id));
diesel::joinable!(transaction_tags -> transactions (transaction_id));
diesel::joinable!(transactions -> bank_accounts (bank_account_id));

diesel::allow_tables_to_appear_in_same_query!(
    account_balances,
    account_details,
    assets,
    bank_account_providers,
    bank_accounts,
    budget_items,
    evaluations,
    fund_holdings,
    goals,
    planning_settings,
    positions,
    pots,
    providers,
    securities,
    tags,
    tax_allowances,
    transaction_details,
    transaction_providers,
    transaction_tags,
    transactions,
);
