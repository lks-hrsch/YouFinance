//! Transactions from a bank statement or from the agent, without adding any twice.

use std::collections::BTreeMap;

use base64::{
    engine::general_purpose::STANDARD,
    Engine,
};
use diesel::{
    prelude::*,
    result::{
        DatabaseErrorKind,
        Error,
    },
    sqlite::SqliteConnection,
};

use super::{
    holdings::files,
    inputs::*,
    names::*,
    store::{
        account_called,
        text,
        Result,
    },
    types::*,
};
use crate::{
    banking::parsers::{
        csv::parse_csv,
        mta::parse_mta,
    },
    model::NewTransaction,
    schema::*,
};

/// Examples in a warning
const EXAMPLES: usize = 3;

struct New {
    transaction: NewTransaction,
    day: Day,
    own_transfer: Option<bool>,
    /// The account itself is the debtor
    own_is_debtor: bool,
}

/// A stored transaction, as far as it is needed to recognise it.
struct Known {
    id: i32,
    words: Vec<String>,
}

type Key = (Day, i32, String);

/// All or nothing: the tool runs in a transaction, and every problem ends it.
pub fn import_transactions(
    connection: &mut SqliteConnection,
    today: Day,
    input: ImportTransactionsInput,
) -> Result<TransactionsSummary> {
    let (account_id, account) = account_called(connection, &input.account)?;
    let account_iban: Option<String> =
        bank_accounts::table.find(account_id).select(bank_accounts::iban).first(connection).map_err(text)?;
    let account_iban = account_iban.as_deref().and_then(iban);
    let new = match (input.path, input.content_base64, input.transactions) {
        (Some(path), None, None) => from_file(&files::read(&path)?, account_id, account_iban.as_deref())?,
        (None, Some(content), None) => {
            let content = STANDARD.decode(content.trim()).map_err(|error| format!("content_base64: {error}"))?;
            from_file(&content, account_id, account_iban.as_deref())?
        }
        (None, None, Some(rows)) => from_rows(rows, account_id, account_iban.as_deref())?,
        _ => return Err("give exactly one of path, content_base64 and transactions".to_string()),
    };

    let read = new.len() as i32;
    let days = || new.iter().map(|new| new.day);
    let (first, last) = (days().min(), days().max());
    let mut warnings = what_looks_odd(&new, today);
    let mut known = known_transactions(connection, account_id)?;
    let mut by_key: BTreeMap<Key, Vec<New>> = BTreeMap::new();
    for new in new {
        let key = (new.day, new.transaction.amount_minor, new.transaction.currency_code.clone());
        by_key.entry(key).or_default().push(new);
    }

    let (mut added, mut updated) = (0, 0);
    let mut doubtful = Vec::new();
    for (key, new) in by_key {
        for (new, same) in find_known(new, known.remove(&key).unwrap_or_default()) {
            let id = match same {
                Some((id, in_common)) => {
                    if !in_common {
                        doubtful.push(describe(&new));
                    }
                    updated += i32::from(say_own_transfer(connection, id, new.own_transfer)?);
                    continue;
                }
                None => insert(connection, new.transaction, new.own_is_debtor)?,
            };
            added += 1;
            say_own_transfer(connection, id, new.own_transfer)?;
        }
    }
    if !doubtful.is_empty() {
        warnings.push(format!(
            "{} with the day and amount of a known transaction, but nothing else in common, taken as the same: {}",
            doubtful.len(),
            examples(&doubtful)
        ));
    }
    Ok(TransactionsSummary { account, read, added, already_there: read - added, updated, first, last, warnings })
}

// --- reading -----------------------------------------------------------------------------------------------------------

fn from_file(content: &[u8], account_id: i32, account_iban: Option<&str>) -> Result<Vec<New>> {
    let content = files::decode(content);
    let is_mt940 = content.starts_with(":20:") || content.contains("\n:61:") || content.contains("\n:20:");
    let found = if is_mt940 {
        parse_mta(content.as_bytes(), account_id)?
    } else if content.contains("IBAN Auftragskonto") {
        parse_csv(content.as_bytes(), account_id)?
    } else {
        return Err(
            "this is neither MT940 nor the CSV format that is known (with a column 'IBAN Auftragskonto'). Read \
                    the file yourself and give its rows as transactions"
                .to_string(),
        );
    };

    let mut owners: Vec<String> =
        found.iter().filter_map(|found| iban(found.debtor_iban.as_deref().unwrap_or_default())).collect();
    owners.sort();
    owners.dedup();
    if owners.len() > 1 {
        return Err("the file has transactions of several accounts, import one at a time".to_string());
    }
    if let Some((owner, expected)) = owners.first().zip(account_iban).filter(|(owner, expected)| owner != expected) {
        let end = |iban: &str| iban[iban.len() - 4..].to_string();
        return Err(format!(
            "the file belongs to the account with the IBAN …{}, but this one has …{}",
            end(owner),
            end(expected)
        ));
    }
    found.into_iter().enumerate().map(|(index, found)| check(found, None, true, index)).collect()
}

/// Stored the way GoCardless does it, so that a later connection to the bank recognises them: whoever pays is the debtor.
fn from_rows(rows: Vec<NewBooking>, account_id: i32, account_iban: Option<&str>) -> Result<Vec<New>> {
    let filled = |text: Option<String>| text.map(|text| text.trim().to_string()).filter(|text| !text.is_empty());
    let cents = |amount: Money, index: usize| {
        i32::try_from(amount.0).map_err(|_| format!("transaction {}: the amount {amount} is too large", index + 1))
    };
    let rows = rows.into_iter().enumerate().map(|(index, row)| {
        let outgoing = row.amount < Money::ZERO;
        let other_iban = filled(row.counterparty_iban).map(|number| iban(&number).unwrap_or(number));
        let other = (filled(row.counterparty), other_iban);
        let own = (None, account_iban.map(str::to_string));
        let (debtor, creditor) = if outgoing { (own, other) } else { (other, own) };
        let transaction = NewTransaction {
            booking_text: String::new(),
            debtor_name: debtor.0,
            debtor_iban: debtor.1,
            debtor_bic: None,
            creditor_name: creditor.0,
            creditor_iban: creditor.1,
            creditor_bic: None,
            amount_minor: cents(row.amount, index)?,
            currency_code: filled(row.currency).unwrap_or_else(|| "EUR".to_string()),
            booking_date: row.date.to_string(),
            value_date: row.value_date.map(|day| day.to_string()),
            balance_after_minor: row.balance_after.map(|balance| cents(balance, index)).transpose()?,
            mandate_reference: filled(row.mandate_reference),
            remittance_information: filled(row.text),
            bank_account_id: account_id,
        };
        check(transaction, row.own_transfer, outgoing, index)
    });
    rows.collect()
}

fn check(
    mut transaction: NewTransaction,
    own_transfer: Option<bool>,
    own_is_debtor: bool,
    index: usize,
) -> Result<New> {
    let fail = |problem: String| Err(format!("transaction {}: {problem}", index + 1));
    let Some(day) = transaction.booking_date.get(..10).and_then(|date| date.parse::<Day>().ok()) else {
        return fail(format!("'{}' is not a date", transaction.booking_date));
    };
    transaction.currency_code = transaction.currency_code.trim().to_uppercase();
    let currency = &transaction.currency_code;
    if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return fail(format!("'{currency}' is not a currency, e.g. EUR"));
    }
    // the parsers cut off what does not fit
    if [i32::MIN, i32::MAX].contains(&transaction.amount_minor) {
        return fail("the amount is too large".to_string());
    }
    Ok(New { transaction, day, own_transfer, own_is_debtor })
}

fn what_looks_odd(new: &[New], today: Day) -> Vec<String> {
    let mut warnings = Vec::new();
    if new.is_empty() {
        warnings.push("there are no transactions in it".to_string());
    }
    let mut warn = |problem: &str, odd: &dyn Fn(&New) -> bool| {
        let odd: Vec<String> = new.iter().filter(|new| odd(new)).map(describe).collect();
        if !odd.is_empty() {
            warnings.push(format!("{} {problem}: {}", odd.len(), examples(&odd)));
        }
    };
    warn("without an amount", &|new| new.transaction.amount_minor == 0);
    warn("in the future", &|new| new.day > today);
    warnings
}

fn describe(new: &New) -> String {
    let found = &new.transaction;
    let other = if new.own_is_debtor { &found.creditor_name } else { &found.debtor_name };
    let other = other.as_deref().map(|name| format!(" {name}")).unwrap_or_default();
    format!("{} {} {}{other}", new.day, Money(found.amount_minor.into()), found.currency_code)
}

fn examples(all: &[String]) -> String {
    let more = if all.len() > EXAMPLES { format!(" and {} more", all.len() - EXAMPLES) } else { String::new() };
    format!("{}{more}", all[..all.len().min(EXAMPLES)].join("; "))
}

// --- what is known already ---------------------------------------------------------------------------------------------

/// Also deleted ones: they must not come back.
fn known_transactions(connection: &mut SqliteConnection, account_id: i32) -> Result<BTreeMap<Key, Vec<Known>>> {
    type Found = (i32, String, i32, String, Option<String>, Option<String>, String, Option<String>);

    let mut known: BTreeMap<Key, Vec<Known>> = BTreeMap::new();
    for (id, date, amount, currency, debtor, creditor, title, purpose) in transactions::table
        .filter(transactions::bank_account_id.eq(account_id))
        .select((
            transactions::id,
            transactions::booking_date,
            transactions::amount_minor,
            transactions::currency_code,
            transactions::debtor_name,
            transactions::creditor_name,
            transactions::booking_text,
            transactions::remittance_information,
        ))
        .order(transactions::id)
        .load::<Found>(connection)
        .map_err(text)?
    {
        if let Some(Ok(day)) = date.get(..10).map(str::parse::<Day>) {
            let words = all_words([debtor.as_deref(), creditor.as_deref(), Some(&title), purpose.as_deref()]);
            known.entry((day, amount, currency.trim().to_uppercase())).or_default().push(Known { id, words });
        }
    }
    Ok(known)
}

fn all_words(texts: [Option<&str>; 4]) -> Vec<String> {
    let mut words: Vec<String> = texts.into_iter().flatten().flat_map(words).collect();
    words.sort();
    words
}

/// Each transaction of one day and amount with the known one it is, and whether the two have a word in common. Only as
/// many are new as there are more of them than known ones; those with the same text find each other first.
fn find_known(new: Vec<New>, mut known: Vec<Known>) -> Vec<(New, Option<(i32, bool)>)> {
    let words: Vec<Vec<String>> = new
        .iter()
        .map(|new| &new.transaction)
        .map(|new| {
            let purpose = new.remittance_information.as_deref();
            all_words([new.debtor_name.as_deref(), new.creditor_name.as_deref(), Some(&new.booking_text), purpose])
        })
        .collect();
    let mut same: Vec<Option<(i32, bool)>> = vec![None; new.len()];
    let common = |a: &[String], b: &[String]| a.iter().filter(|word| b.contains(word)).count();
    while !known.is_empty() {
        let open = (0..new.len()).filter(|index| same[*index].is_none());
        let pairs = open.flat_map(|index| (0..known.len()).map(move |position| (index, position)));
        let best = pairs.max_by_key(|(index, position)| {
            let (new, known) = (&words[*index], &known[*position].words);
            (new == known, common(new, known), std::cmp::Reverse((*index, *position)))
        });
        let Some((index, position)) = best else { break };
        let known = known.remove(position);
        let in_common = words[index].is_empty() || known.words.is_empty() || common(&words[index], &known.words) > 0;
        same[index] = Some((known.id, in_common));
    }
    new.into_iter().zip(same).collect()
}

// --- writing -----------------------------------------------------------------------------------------------------------

/// The table may allow only one transaction with the same day, amount and IBANs. The second of two equal payments is then
/// stored without the side of the account itself, which the account knows anyway.
fn insert(connection: &mut SqliteConnection, mut new: NewTransaction, own_is_debtor: bool) -> Result<i32> {
    let mut insert = |new: &NewTransaction| {
        diesel::insert_into(transactions::table).values(new).returning(transactions::id).get_result::<i32>(connection)
    };
    match insert(&new) {
        Err(Error::DatabaseError(DatabaseErrorKind::UniqueViolation, _)) => {
            let own = if own_is_debtor {
                (&mut new.debtor_name, &mut new.debtor_iban)
            } else {
                (&mut new.creditor_name, &mut new.creditor_iban)
            };
            (*own.0, *own.1) = (None, None);
            insert(&new).map_err(text)
        }
        result => result.map_err(text),
    }
}

/// Returns whether this is news.
fn say_own_transfer(connection: &mut SqliteConnection, id: i32, own_transfer: Option<bool>) -> Result<bool> {
    let Some(own_transfer) = own_transfer else { return Ok(false) };
    let known: Option<bool> = transaction_details::table
        .find(id)
        .select(transaction_details::own_transfer)
        .first(connection)
        .optional()
        .map_err(text)?;
    if known == Some(own_transfer) {
        return Ok(false);
    }
    diesel::replace_into(transaction_details::table)
        .values((transaction_details::transaction_id.eq(id), transaction_details::own_transfer.eq(own_transfer)))
        .execute(connection)
        .map_err(text)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use diesel::{
        connection::SimpleConnection,
        dsl::sql,
        sql_types::Text,
    };
    use rstest::rstest;
    use serde_json::{
        json,
        Value,
    };

    use super::*;
    use crate::{
        database::test_connection,
        planning::{
            store,
            tools::run,
        },
    };

    const OWN: &str = "DE09000000000000000001";
    const OTHER: &str = "DE52000000000000000003";

    fn database() -> SqliteConnection {
        let mut connection = test_connection();
        run(&mut connection, "set_account", json!({ "name": "Main", "iban": OWN })).unwrap();
        connection
    }

    /// Another version of the app has a table in which two equal payments are allowed.
    fn without_unique_constraint() -> SqliteConnection {
        let mut connection = database();
        let table: String = diesel::select(sql::<Text>("(SELECT sql FROM sqlite_master WHERE name = 'transactions')"))
            .get_result(&mut connection)
            .unwrap();
        if let Some((columns, _)) = table.split_once("UNIQUE") {
            let columns = columns.trim_end().trim_end_matches(',');
            connection.batch_execute(&format!("DROP TABLE transactions; {columns})")).unwrap();
        }
        connection
    }

    fn import(connection: &mut SqliteConnection, rows: Value) -> Value {
        run(connection, "import_transactions", json!({ "account": "Main", "transactions": rows })).unwrap()
    }

    fn counts(summary: &Value) -> [i64; 3] {
        ["read", "added", "already_there"].map(|count| summary[count].as_i64().unwrap())
    }

    fn stored(connection: &mut SqliteConnection) -> Vec<(String, i64)> {
        let plan = store::load(connection, Day::today()).unwrap();
        let short = |one: super::super::bookings::Booking| (one.counterparty.unwrap_or_default(), one.amount.0);
        plan.bookings.into_iter().map(short).collect()
    }

    fn statement() -> Value {
        json!([
            { "date": "2026-03-02", "amount": -1180, "counterparty": "Landlord", "counterparty_iban": OTHER },
            { "date": "2026-03-03", "amount": -12.34, "counterparty": "Bakery", "text": "Card payment" },
            { "date": "2026-03-27", "amount": 3100, "counterparty": "Employer", "value_date": "2026-03-28",
              "balance_after": 2907.66, "mandate_reference": "M-1" },
        ])
    }

    #[test]
    fn the_same_statement_adds_nothing() {
        let mut connection = database();
        let first = import(&mut connection, statement());
        assert_eq!(counts(&first), [3, 3, 0]);
        assert_eq!((&first["first"], &first["last"]), (&json!("2026-03-02"), &json!("2026-03-27")));
        assert_eq!(first["warnings"], json!([]));
        let again = import(&mut connection, statement());
        assert_eq!((counts(&again), &again["warnings"]), ([3, 0, 3], &json!([])));

        // the next statement begins before the last one ended
        let mut next = statement();
        next.as_array_mut().unwrap().remove(0);
        next.as_array_mut().unwrap().push(json!({ "date": "2026-04-02", "amount": -1180, "counterparty": "Landlord" }));
        assert_eq!(counts(&import(&mut connection, next)), [3, 1, 2]);
        assert_eq!(stored(&mut connection).len(), 4);
    }

    #[test]
    fn fields_end_up_where_a_bank_connection_puts_them() {
        let mut connection = database();
        import(&mut connection, statement());
        let all: Vec<crate::model::Transaction> =
            transactions::table.select(crate::model::Transaction::as_select()).load(&mut connection).unwrap();
        let (rent, salary) = (&all[0], &all[2]);
        assert_eq!((rent.debtor_iban.as_deref(), rent.creditor_iban.as_deref()), (Some(OWN), Some(OTHER)));
        assert_eq!((salary.debtor_name.as_deref(), salary.creditor_iban.as_deref()), (Some("Employer"), Some(OWN)));
        assert_eq!((salary.value_date.as_deref(), salary.balance_after_minor), (Some("2026-03-28"), Some(290766)));
        assert_eq!(salary.mandate_reference.as_deref(), Some("M-1"));
        // the balance after the last transaction is the one of the account
        let accounts = run(&mut connection, "accounts", json!({})).unwrap();
        assert!(accounts.to_string().contains("2907.66"), "{accounts}");
    }

    /// Two coffees are two payments, and importing them again does not make it four.
    #[rstest]
    #[case::with_iban(json!({ "date": "2026-03-02", "amount": -3.5, "counterparty": "Cafe", "counterparty_iban": OTHER }))]
    #[case::without_iban(json!({ "date": "2026-03-02", "amount": -3.5, "counterparty": "Cafe" }))]
    #[case::incoming(json!({ "date": "2026-03-02", "amount": 3.5, "counterparty": "Cafe", "counterparty_iban": OTHER }))]
    fn equal_payments_are_all_kept(#[case] row: Value) {
        for mut connection in [database(), without_unique_constraint()] {
            assert_eq!(counts(&import(&mut connection, json!([row]))), [1, 1, 0]);
            let three = json!([row, row, row]);
            assert_eq!(counts(&import(&mut connection, three.clone())), [3, 2, 1]);
            assert_eq!(counts(&import(&mut connection, three)), [3, 0, 3]);
            let stored = stored(&mut connection);
            assert_eq!(stored.len(), 3);
            assert!(stored.iter().all(|(counterparty, _)| counterparty == "Cafe"), "{stored:?}");
        }
    }

    #[test]
    fn adds_the_one_that_is_not_there_yet() {
        let mut connection = database();
        let row = |name: &str| json!({ "date": "2026-03-02", "amount": -20, "counterparty": name });
        import(&mut connection, json!([row("Cinema")]));
        assert_eq!(counts(&import(&mut connection, json!([row("Theatre"), row("CINEMA")]))), [2, 1, 1]);
        assert_eq!(stored(&mut connection), [("Cinema".to_string(), -2000), ("Theatre".to_string(), -2000)]);
        // one that has nothing in common is more likely the same one with another text than a new one, but who knows
        let doubtful = import(&mut connection, json!([row("Museum")]));
        assert_eq!(counts(&doubtful), [1, 0, 1]);
        assert!(doubtful["warnings"][0].as_str().unwrap().contains("2026-03-02 -20.00 EUR Museum"), "{doubtful}");
    }

    #[test]
    fn deleted_transactions_do_not_come_back() {
        let mut connection = database();
        import(&mut connection, statement());
        diesel::update(transactions::table)
            .set(transactions::deleted_at.eq("2026-04-01"))
            .execute(&mut connection)
            .unwrap();
        assert_eq!(counts(&import(&mut connection, statement())), [3, 0, 3]);
        assert_eq!(stored(&mut connection), []);
    }

    #[test]
    fn what_is_said_about_transfers_can_be_changed() {
        let mut connection = database();
        let rows = |own: Value| json!([{ "date": "2026-03-02", "amount": -50, "text": "Pot", "own_transfer": own }]);
        let is_transfer =
            |connection: &mut SqliteConnection| store::load(connection, Day::today()).unwrap().bookings[0].own_transfer;
        import(&mut connection, rows(Value::Null));
        assert!(!is_transfer(&mut connection));
        for (own, updated) in [(json!(true), 1), (json!(true), 0), (Value::Null, 0)] {
            assert_eq!(import(&mut connection, rows(own))["updated"], updated);
            assert!(is_transfer(&mut connection));
        }
        assert_eq!(import(&mut connection, rows(json!(false)))["updated"], 1);
        assert!(!is_transfer(&mut connection));
    }

    #[rstest]
    #[case::date(json!({ "date": "31.12.2026", "amount": 1 }), "date")]
    #[case::currency(json!({ "date": "2026-12-31", "amount": 1, "currency": "Euro" }), "transaction 2: 'EURO'")]
    #[case::amount(json!({ "date": "2026-12-31", "amount": 99999999 }), "transaction 2: the amount")]
    #[case::unknown_field(json!({ "date": "2026-12-31", "amount": 1, "payee": "X" }), "payee")]
    fn one_wrong_row_stops_everything(#[case] wrong: Value, #[case] problem: &str) {
        let mut connection = database();
        let rows = json!([{ "date": "2026-12-30", "amount": 1 }, wrong]);
        let input = json!({ "account": "Main", "transactions": rows });
        let error = run(&mut connection, "import_transactions", input).unwrap_err();
        assert!(error.contains(problem), "{error}");
        assert_eq!(stored(&mut connection), []);
    }

    #[rstest]
    #[case::no_source(json!({ "account": "Main" }), "exactly one")]
    #[case::two_sources(json!({ "account": "Main", "path": "/x.csv", "transactions": [] }), "exactly one")]
    #[case::no_account(json!({ "account": "Nowhere", "transactions": [] }), "no account 'Nowhere'")]
    #[case::no_file(json!({ "account": 1, "path": "/nowhere.csv" }), "nowhere.csv")]
    fn says_what_is_wrong(#[case] input: Value, #[case] problem: &str) {
        let error = run(&mut database(), "import_transactions", input).unwrap_err();
        assert!(error.contains(problem), "{error}");
    }

    #[test]
    fn odd_rows_are_named() {
        let odd = import(&mut database(), json!([{ "date": "2999-01-01", "amount": 0 }]));
        assert_eq!(odd["warnings"].as_array().unwrap().len(), 2, "{odd}");
        assert_eq!(import(&mut database(), json!([]))["warnings"].as_array().unwrap().len(), 1);
    }

    // --- files ---

    fn csv(own: &str) -> String {
        let header = "Bezeichnung Auftragskonto;IBAN Auftragskonto;BIC Auftragskonto;Bankname Auftragskonto;Buchungstag;\
                      Valutadatum;Name Zahlungsbeteiligter;IBAN Zahlungsbeteiligter;BIC (SWIFT-Code) Zahlungsbeteiligter;\
                      Buchungstext;Verwendungszweck;Betrag;Waehrung;Saldo nach Buchung;Bemerkung;\
                      Gekennzeichneter Umsatz;Glaeubiger ID;Mandatsreferenz";
        let row = |rest: &str| format!("Giro;{own};TESTDEFF;Testbank;{rest}");
        let rent = format!(
            "02.03.2026;02.03.2026;Hausverwaltung Süd;{OTHER};TESTDEFF;Dauerauftrag;Miete;-1.180,00;EUR;820,00;;;;"
        );
        let salary = "27.03.2026;27.03.2026;Employer;;;Gehalt;März;3.100,00;EUR;3.920,00;;;;";
        [header.to_string(), row(&rent), row(salary)].join("\n")
    }

    fn import_file(connection: &mut SqliteConnection, content: &[u8]) -> Result<Value> {
        let content = STANDARD.encode(content);
        run(connection, "import_transactions", json!({ "account": "main", "content_base64": content }))
    }

    #[test]
    fn reads_a_bank_statement() {
        let mut connection = database();
        let content = csv(OWN);
        assert_eq!(counts(&import_file(&mut connection, content.as_bytes()).unwrap()), [2, 2, 0]);
        assert_eq!(
            stored(&mut connection),
            [("Hausverwaltung Süd".to_string(), -118000), ("Employer".to_string(), 310000)]
        );
        // the same in the encoding of old programs
        let latin: Vec<u8> = content.chars().map(|character| character as u8).collect();
        let again = import_file(&mut connection, &latin).unwrap();
        assert_eq!((counts(&again), &again["warnings"]), ([2, 0, 2], &json!([])));
        // and as rows that the agent read from it
        let rows = json!([{ "date": "2026-03-27", "amount": 3100, "counterparty": "EMPLOYER" }]);
        assert_eq!(counts(&import(&mut connection, rows)), [1, 0, 1]);
    }

    #[test]
    fn the_file_of_another_account_is_refused() {
        let error = import_file(&mut database(), csv(OTHER).as_bytes()).unwrap_err();
        assert!(error.contains("…0003") && !error.contains(OTHER), "{error}");
    }

    #[test]
    fn reads_mt940() {
        let mut connection = database();
        let content = format!(
            ":20:STARTUMSE\n:25:{OWN}\n:28C:1/1\n:60F:C260301EUR2000,00\n\
             :61:2603020302D1180,00NDDTNONREF\n:86:105?00LASTSCHRIFT?20Miete?31{OTHER}?32Hausverwaltung\n\
             :61:2603270327C3100,00NTRFNONREF\n:86:166?00GEHALT?20Lohn?32Employer\n:62F:C260331EUR3920,00\n-"
        );
        let summary = import_file(&mut connection, content.as_bytes()).unwrap();
        assert_eq!(counts(&summary), [2, 2, 0], "{summary}");
        assert_eq!(
            stored(&mut connection),
            [("Hausverwaltung".to_string(), -118000), ("Employer".to_string(), 310000)]
        );
    }

    #[test]
    fn an_unknown_file_is_not_guessed() {
        let error = import_file(&mut database(), b"Date,Amount\n2026-01-01,5").unwrap_err();
        assert!(error.contains("neither"), "{error}");
    }
}
