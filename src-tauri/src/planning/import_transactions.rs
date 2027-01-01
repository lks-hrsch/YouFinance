//! Transactions from a bank statement or from the agent, without adding any twice.

use std::collections::{
    BTreeMap,
    HashSet,
};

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
    bookings::{
        account_number,
        joined,
        payee,
        Booking,
        Side,
        Stored,
    },
    duplicates::*,
    holdings::files,
    inputs::*,
    model::*,
    names::*,
    store::{
        account_called,
        accounts,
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
/// What may be another payment is listed, so that it can be checked
const DOUBTFUL_EXAMPLES: usize = 100;

struct New {
    transaction: NewTransaction,
    day: Day,
    own_transfer: Option<bool>,
    /// The account itself is the debtor
    own_is_debtor: bool,
    is_mt940: bool,
}

/// A stored transaction, as far as it is needed to recognise it.
struct Known {
    id: i32,
    day: Day,
    value_date: Option<String>,
    amount: Money,
    currency: String,
    /// Two if it is not certain which side is the account itself
    readings: Vec<Payment>,
    /// To tell the user which one it is
    name: String,
    deleted: bool,
}

/// The account that gets the transactions.
struct Target<'a> {
    id: i32,
    name: &'a str,
    iban: Option<String>,
    accounts: &'a [Row<Account>],
    stored: &'a Stored,
}

/// All or nothing: the tool runs in a transaction, and every problem ends it.
pub fn import_transactions(
    connection: &mut SqliteConnection,
    today: Day,
    input: ImportTransactionsInput,
) -> Result<TransactionsSummary> {
    let (account_id, account) = account_called(connection, &input.account)?;
    let accounts = accounts(connection)?;
    let stored = Stored::load(connection, &accounts)?;
    let own = accounts.iter().find(|account| account.id == account_id);
    let target = Target {
        id: account_id,
        name: &account,
        iban: own.and_then(|account| iban(account.iban.as_deref()?)),
        accounts: &accounts,
        stored: &stored,
    };
    let new = match (input.path, input.content_base64, input.transactions) {
        (Some(path), None, None) => from_file(&files::read(&path)?, &target)?,
        (None, Some(content), None) => {
            let content = STANDARD.decode(content.trim()).map_err(|error| format!("content_base64: {error}"))?;
            from_file(&content, &target)?
        }
        (None, None, Some(rows)) => from_rows(rows, &target)?,
        _ => return Err("give exactly one of path, content_base64 and transactions".to_string()),
    };

    let read = new.len() as i32;
    let days = || new.iter().map(|new| new.day);
    let (first, last) = (days().min(), days().max());
    let mut warnings = what_looks_odd(&new, today);

    let own = own_side(&new, &target);
    let known = known_transactions(&target, &own);
    let (mut added, mut updated) = (0, 0);
    let mut doubtful = Vec::new();
    for (new, same) in find_known(new, &known, &own) {
        match same {
            Some((known, Likeness::Same)) => {
                let is_put_right = !new.fits(known) && put_right(connection, known.id, &new.transaction)?;
                let is_news = say_own_transfer(connection, known.id, new.own_transfer)?;
                updated += i32::from(is_put_right || is_news);
            }
            // whatever is said about the new one may not be true for the known one
            Some((known, _)) => doubtful.push(format!("{} (known: {})", describe(&new), known.name)),
            None => {
                let id = insert(connection, new.transaction, new.own_is_debtor)?;
                added += 1;
                say_own_transfer(connection, id, new.own_transfer)?;
            }
        }
    }
    if !doubtful.is_empty() {
        warnings.push(format!(
            "{} taken as known because day and amount are the same, but it is not certain that they are. Nothing was \
             added or changed for them. To add one that is another payment, import it again together with the known \
             one: {}",
            doubtful.len(),
            examples(&doubtful, DOUBTFUL_EXAMPLES)
        ));
    }
    Ok(TransactionsSummary { account, read, added, already_there: read - added, updated, first, last, warnings })
}

// --- reading -----------------------------------------------------------------------------------------------------------

fn from_file(content: &[u8], target: &Target) -> Result<Vec<New>> {
    let content = files::decode(content);
    let is_mt940 = content.starts_with(":20:") || content.contains("\n:61:") || content.contains("\n:20:");
    let found = if is_mt940 {
        parse_mta(content.as_bytes(), target.id)?
    } else if content.contains("IBAN Auftragskonto") {
        parse_csv(content.as_bytes(), target.id)?
    } else {
        return Err(
            "this is neither MT940 nor the CSV format that is known (with a column 'IBAN Auftragskonto'). Read \
                    the file yourself and give its rows as transactions"
                .to_string(),
        );
    };

    let owners: HashSet<String> = found
        .iter()
        .filter_map(|found| found.debtor_iban.as_deref().map(account_number))
        .filter(|owner| !owner.is_empty())
        .collect();
    if owners.len() > 1 {
        return Err("the file has transactions of several accounts, import one at a time".to_string());
    }
    if let Some(owner) = owners.iter().next() {
        check_owner(owner, target)?;
    }
    let new = found.into_iter().enumerate().map(|(index, found)| check(found, None, true, index));
    new.map(|new| Ok(New { is_mt940, ..new? })).collect()
}

/// The file has to belong to the account, and to no other one. What the user said about an account counts more than what
/// its transactions show, which may come from a wrong file.
fn check_owner(owner: &str, target: &Target) -> Result<()> {
    let end = |number: &str| number.chars().skip(number.chars().count().saturating_sub(4)).collect::<String>();
    let others = || target.accounts.iter().filter(|account| account.id != target.id);
    let has = |account: &Row<Account>| is_number_of(owner, account.iban.as_deref().unwrap_or_default());
    let shows = |id: i32| target.stored.own_side(id).1.is_some_and(|number| is_number_of(owner, &number));

    if target.iban.as_deref().is_some_and(|iban| is_number_of(owner, iban)) {
        return Ok(());
    }
    if let Some(other) = others().find(|account| has(account)) {
        return Err(format!(
            "the file belongs to the account '{}' (…{}), not to '{}'",
            other.name,
            end(owner),
            target.name
        ));
    }
    if let Some(other) = others().filter(|_| !shows(target.id)).find(|account| shows(account.id)) {
        return Err(format!(
            "the file belongs to '{}' (…{}), as the transactions of that account show, not to '{}'. If that is wrong, \
             enter the IBAN of '{}' first",
            other.name,
            end(owner),
            target.name,
            target.name
        ));
    }
    match (iban(owner), &target.iban) {
        (Some(owner), Some(expected)) => Err(format!(
            "the file belongs to the account with the IBAN …{}, but this one has …{}",
            end(&owner),
            end(expected)
        )),
        _ => Ok(()),
    }
}

/// Whether both are the same account. MT940 files may have "bank code/account number", which are parts of a German IBAN.
fn is_number_of(number: &str, iban: &str) -> bool {
    let iban = account_number(iban);
    let Some((bank, account)) = number.split_once('/').filter(|_| iban.starts_with("DE") && iban.len() == 22) else {
        return !number.is_empty() && number == iban;
    };
    let digits: String = account.chars().take_while(char::is_ascii_digit).collect();
    !digits.is_empty() && iban.get(4..) == Some(&format!("{bank}{digits:0>10}"))
}

/// Stored the way GoCardless does it: whoever pays is the debtor. A sync only knows a transaction again by day, amount and
/// both IBANs. So a later connection to the bank recognises a row if the account had its IBAN and the row has the one of the
/// counterparty, and adds any other a second time.
fn from_rows(rows: Vec<NewBooking>, target: &Target) -> Result<Vec<New>> {
    let filled = |text: Option<String>| text.map(|text| text.trim().to_string()).filter(|text| !text.is_empty());
    let cents = |amount: Money, index: usize| {
        i32::try_from(amount.0).map_err(|_| format!("transaction {}: the amount {amount} is too large", index + 1))
    };
    let rows = rows.into_iter().enumerate().map(|(index, row)| {
        let outgoing = row.amount < Money::ZERO;
        let other_iban = filled(row.counterparty_iban).map(|number| iban(&number).unwrap_or(number));
        let other = (filled(row.counterparty), other_iban);
        let own = (None, target.iban.clone());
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
            bank_account_id: target.id,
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
    Ok(New { transaction, day, own_transfer, own_is_debtor, is_mt940: false })
}

fn what_looks_odd(new: &[New], today: Day) -> Vec<String> {
    let mut warnings = Vec::new();
    if new.is_empty() {
        warnings.push("there are no transactions in it".to_string());
    }
    let mut warn = |problem: &str, odd: &dyn Fn(&New) -> bool| {
        let odd: Vec<String> = new.iter().filter(|new| odd(new)).map(describe).collect();
        if !odd.is_empty() {
            warnings.push(format!("{} {problem}: {}", odd.len(), examples(&odd, EXAMPLES)));
        }
    };
    warn("without an amount", &|new| new.transaction.amount_minor == 0);
    warn("in the future", &|new| new.day > today);
    warnings
}

fn describe(new: &New) -> String {
    let found = &new.transaction;
    let other = new.other_side().0.as_deref().map(|name| format!(" {name}")).unwrap_or_default();
    format!("{} {} {}{other}", new.day, Money(found.amount_minor.into()), found.currency_code)
}

fn examples(all: &[String], most: usize) -> String {
    let more = if all.len() > most { format!(" and {} more", all.len() - most) } else { String::new() };
    format!("{}{more}", all[..all.len().min(most)].join("; "))
}

// --- what is known already ---------------------------------------------------------------------------------------------

impl New {
    fn own_side(&self) -> (&Option<String>, &Option<String>) {
        let found = &self.transaction;
        if self.own_is_debtor {
            (&found.debtor_name, &found.debtor_iban)
        } else {
            (&found.creditor_name, &found.creditor_iban)
        }
    }

    fn other_side(&self) -> (&Option<String>, &Option<String>) {
        let found = &self.transaction;
        if self.own_is_debtor {
            (&found.creditor_name, &found.creditor_iban)
        } else {
            (&found.debtor_name, &found.debtor_iban)
        }
    }

    fn fits(&self, known: &Known) -> bool {
        known.day == self.day && known.currency == self.transaction.currency_code
    }

    /// Until January 2027, the value date in an MT940 file was stored as the booking day, and the booking day as the value
    /// date, with the year of the other one.
    fn days_before(&self) -> Option<(Day, String)> {
        let value_date: Day = self.transaction.value_date.as_deref()?.parse().ok()?;
        Some((value_date, format!("{}{}", value_date.0.format("%Y"), self.day.0.format("-%m-%d"))))
    }

    /// Whether the known one was read from the same line at that time. A currency that was only in `:60M:` was then EUR.
    fn was_read_as(&self, known: &Known) -> bool {
        let days = (known.day, known.value_date.clone());
        let days_before = self.days_before().map(|(day, value_date)| (day, Some(value_date)));
        let currency = &self.transaction.currency_code;
        (days_before.as_ref() == Some(&days) || days == (self.day, self.transaction.value_date.clone()))
            && (known.currency == *currency || self.is_mt940 && known.currency == "EUR")
    }

    fn payment(&self, value_date: Option<&str>, own_name: Option<&str>) -> Payment {
        let found = &self.transaction;
        let (name, number) = self.other_side();
        let booking = Booking {
            counterparty: name.clone(),
            iban: number.as_deref().and_then(iban),
            text: joined(&found.booking_text, found.remittance_information.as_deref()),
            mandate: found.mandate_reference.clone(),
            ..Default::default()
        };
        Payment::new(&booking, value_date, found.balance_after_minor, own_name)
    }
}

/// The account itself, as the user, the new transactions or the known ones name it.
fn own_side(new: &[New], target: &Target) -> Side {
    let (name, number) = target.stored.own_side(target.id);
    let mut sides = new.iter().map(New::own_side);
    let named = sides.clone().find_map(|(name, _)| name.clone());
    let numbered = sides.find_map(|(_, number)| number.as_deref().map(account_number));
    (named.or(name), target.iban.clone().or(numbered).or(number))
}

/// Also deleted ones: they must not come back.
fn known_transactions(target: &Target, own: &Side) -> Vec<Known> {
    let own_name = own.0.as_deref();
    let known = target.stored.of_account(target.id, own).into_iter().filter_map(|found| {
        let booking = found.readings.first()?;
        let payment =
            |booking: &Booking| Payment::new(booking, found.value_date.as_deref(), found.balance_after, own_name);
        let name = Some(payee(booking).0).filter(|name| !name.is_empty());
        let deleted = if found.deleted { ", deleted" } else { "" };
        Some(Known {
            id: booking.id,
            day: booking.day,
            value_date: found.value_date.clone(),
            amount: booking.amount,
            currency: booking.currency.clone(),
            readings: found.readings.iter().map(payment).collect(),
            name: format!("{}{deleted}", name.as_deref().unwrap_or("without name and text")),
            deleted: found.deleted,
        })
    });
    known.collect()
}

/// Each new transaction with the known one it is, and how certain that is.
fn find_known<'a>(new: Vec<New>, known: &'a [Known], own: &Side) -> Vec<(New, Option<(&'a Known, Likeness)>)> {
    let mut by_day: BTreeMap<(Day, Money), Vec<usize>> = BTreeMap::new();
    for (position, known) in known.iter().enumerate() {
        by_day.entry((known.day, known.amount)).or_default().push(position);
    }
    let mut pairs = Vec::new();
    for (index, new) in new.iter().enumerate() {
        let own_name = own.0.as_deref();
        let value_date = new.transaction.value_date.as_deref();
        let (payment, without_value_date) = (new.payment(value_date, own_name), new.payment(None, own_name));
        let day_before = new.days_before().map(|(day, _)| day).filter(|day| *day != new.day);
        let amount = Money(new.transaction.amount_minor.into());
        let same_days = [Some(new.day), day_before].into_iter().flatten().filter_map(|day| by_day.get(&(day, amount)));
        for &position in same_days.flatten() {
            let known = &known[position];
            let fits = new.fits(known);
            if !fits && !new.was_read_as(known) {
                continue;
            }
            let payment = if fits { &payment } else { &without_value_date };
            let readings = known.readings.iter().map(|other| (compare(payment, other), closeness(payment, other)));
            if let Some((likeness, closeness)) = readings.max().filter(|best| best.0 != Likeness::Different) {
                let order = (closeness, fits, !known.deleted);
                pairs.push(Pair { new: index, known: position, likeness, order });
            }
        }
    }
    let found = pair_up(new.len(), pairs);
    new.into_iter()
        .zip(found)
        .map(|(new, found)| (new, found.map(|(position, likeness)| (&known[position], likeness))))
        .collect()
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

/// Stores the days and the currency as they are read today. Returns whether that is possible: the table may already have
/// another one with the same day, amount and IBANs.
fn put_right(connection: &mut SqliteConnection, id: i32, new: &NewTransaction) -> Result<bool> {
    let changed = diesel::update(transactions::table.find(id))
        .set((
            transactions::booking_date.eq(&new.booking_date),
            transactions::value_date.eq(&new.value_date),
            transactions::currency_code.eq(&new.currency_code),
        ))
        .execute(connection);
    match changed {
        Err(Error::DatabaseError(DatabaseErrorKind::UniqueViolation, _)) => Ok(false),
        result => result.map(|_| true).map_err(text),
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
        // also if the known ones are not in it
        let museum = import(&mut connection, json!([row("Museum")]));
        assert_eq!((counts(&museum), &museum["warnings"]), ([1, 1, 0], &json!([])));
        assert_eq!(counts(&import(&mut connection, json!([row("Theatre"), row("Museum"), row("Cinema")]))), [3, 0, 3]);
    }

    /// A payment of the same day and amount that comes alone, as on the next page of a statement. Whether it is added,
    /// and whether there is a warning.
    #[rstest]
    #[case::other_payee(json!({ "counterparty": "Theatre", "text": "Card payment" }), true, false)]
    #[case::transfer(json!({ "counterparty": "Savings", "text": "SEPA payment", "own_transfer": true }), true, false)]
    #[case::same(json!({ "counterparty": "CINEMA MUSTERSTADT", "own_transfer": true }), false, false)]
    #[case::payee_only_in_the_text(json!({ "text": "CINEMA//MUSTERSTADT/DE", "own_transfer": true }), false, false)]
    #[case::no_payee(json!({ "text": "Card payment", "own_transfer": true }), false, true)]
    #[case::nothing(json!({ "own_transfer": true }), false, true)]
    fn a_single_payment_is_compared_by_payee(#[case] mut row: Value, #[case] added: bool, #[case] warns: bool) {
        let mut connection = database();
        let known = json!({ "date": "2026-12-02", "amount": -20, "counterparty": "Cinema", "text": "Card payment" });
        import(&mut connection, json!([known]));
        (row["date"], row["amount"]) = (json!("2026-12-02"), json!(-20));
        let summary = import(&mut connection, json!([row]));
        assert_eq!(counts(&summary)[1], i64::from(added), "{summary}");
        let warnings = summary["warnings"].to_string();
        assert_eq!(warnings.contains("2026-12-02 -20.00 EUR"), warns, "{summary}");
        // what is said about the new one never ends up at another one in doubt
        let plan = store::load(&mut connection, Day::today()).unwrap();
        let is_transfer = plan.bookings[0].own_transfer;
        assert_eq!(is_transfer, !added && !warns && row["own_transfer"] == json!(true), "{summary}");
    }

    #[test]
    fn a_deleted_payment_does_not_hide_another_one() {
        let mut connection = database();
        let row = |name: &str| json!([{ "date": "2026-12-02", "amount": -20, "counterparty": name }]);
        import(&mut connection, row("Cinema"));
        diesel::update(transactions::table)
            .set(transactions::deleted_at.eq("2026-12-05"))
            .execute(&mut connection)
            .unwrap();
        assert_eq!(counts(&import(&mut connection, row("Theatre"))), [1, 1, 0]);
        assert_eq!(counts(&import(&mut connection, row("Cinema"))), [1, 0, 1]);
        assert_eq!(stored(&mut connection), [("Theatre".to_string(), -2000)]);
    }

    #[test]
    fn a_doubtful_one_can_be_added_together_with_the_known_one() {
        let mut connection = database();
        let row = |text: &str| json!({ "date": "2026-12-02", "amount": -20, "counterparty": "Books", "text": text });
        import(&mut connection, json!([row("Order 4711")]));
        let alone = import(&mut connection, json!([row("Order 4712")]));
        assert_eq!(counts(&alone), [1, 0, 1]);
        assert!(alone["warnings"][0].as_str().unwrap().contains("2026-12-02 -20.00 EUR Books"), "{alone}");
        let both = import(&mut connection, json!([row("Order 4712"), row("Order 4711")]));
        assert_eq!((counts(&both), &both["warnings"]), ([2, 1, 1], &json!([])));
    }

    /// Four payments of one day and amount, as several sources show them. However they come, they are four.
    #[test]
    fn any_order_of_any_mix_adds_up_to_the_same() {
        let shops = [("Kino Blau", "Ticket 4711"), ("Buchladen Ost", "Order 302-118"), ("Café Crème", "")];
        let service = ("PayPal Europe S.a.r.l. et Cie S.C.A", "PP.1234.PP Ihr Einkauf bei Tonwelle AB");
        let row =
            |name: &str, text: &str| json!({ "date": "2026-12-02", "amount": -20, "counterparty": name, "text": text });
        let rows = json!([
            row("KINO BLAU//MUSTERSTADT/DE", "Kartenzahlung"),
            row("Buchladen Ost GmbH", ""),
            row("Cafe Creme", "Kartenzahlung 02.12. 18:33"),
            row("Tonwelle", "PayPal"),
        ]);
        let file = |reversed: bool| {
            let mut lines: Vec<String> = shops
                .iter()
                .chain([&service])
                .map(|(name, text)| format!("02.12.2026;02.12.2026;{name};;;Lastschrift;{text};-20,00;EUR;;;;;"))
                .collect();
            if reversed {
                lines.reverse();
            }
            csv_of(OWN, &lines)
        };
        let mt940 = mt940_of(
            OWN,
            &shops
                .iter()
                .chain([&service])
                .map(|(name, text)| format!(":61:2612021202D20,00NDDTNONREF\n:86:105?00KARTE?20SVWZ+{text}?32{name}"))
                .collect::<Vec<_>>(),
        );
        let steps: [&dyn Fn(&mut SqliteConnection) -> Value; 5] = [
            &|connection| import(connection, rows.clone()),
            &|connection| import(connection, json!([rows[2], rows[0]])),
            &|connection| import_file(connection, file(false).as_bytes()).unwrap(),
            &|connection| import_file(connection, file(true).as_bytes()).unwrap(),
            &|connection| import_file(connection, mt940.as_bytes()).unwrap(),
        ];
        for first in 0..steps.len() {
            for second in 0..steps.len() {
                let mut connection = database();
                for step in [first, second, 0, 1, 2, 3, 4] {
                    let summary = steps[step](&mut connection);
                    assert_eq!(summary["warnings"], json!([]), "{first} {second} {step}");
                }
                assert_eq!(stored(&mut connection).len(), 4, "{first} {second}: {:?}", stored(&mut connection));
            }
        }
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

    /// Lines from the booking day on.
    fn csv_of(own: &str, lines: &[String]) -> String {
        let header = "Bezeichnung Auftragskonto;IBAN Auftragskonto;BIC Auftragskonto;Bankname Auftragskonto;Buchungstag;\
                      Valutadatum;Name Zahlungsbeteiligter;IBAN Zahlungsbeteiligter;BIC (SWIFT-Code) Zahlungsbeteiligter;\
                      Buchungstext;Verwendungszweck;Betrag;Waehrung;Saldo nach Buchung;Bemerkung;\
                      Gekennzeichneter Umsatz;Glaeubiger ID;Mandatsreferenz";
        let lines = lines.iter().map(|line| format!("Giro;{own};TESTDEFF;Testbank;{line}"));
        std::iter::once(header.to_string()).chain(lines).collect::<Vec<_>>().join("\n")
    }

    fn csv(own: &str) -> String {
        let rent = format!(
            "02.03.2026;02.03.2026;Hausverwaltung Süd;{OTHER};TESTDEFF;Dauerauftrag;Miete;-1.180,00;EUR;820,00;;;;"
        );
        let salary = "27.03.2026;27.03.2026;Employer;;;Gehalt;März;3.100,00;EUR;3.920,00;;;;";
        csv_of(own, &[rent, salary.to_string()])
    }

    fn mt940_of(own: &str, lines: &[String]) -> String {
        let lines = lines.join("\n");
        format!(":20:STARTUMSE\n:25:{own}\n:28C:1/1\n:60F:C261201EUR2000,00\n{lines}\n:62F:C261231EUR700,00\n-")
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

    /// The own name is in every line, so it says nothing about the payment.
    #[test]
    fn the_own_name_is_nothing_in_common() {
        let mut connection = database();
        let file = |name: &str, title: &str, text: &str| {
            csv_of(OWN, &[format!("02.12.2026;02.12.2026;{name};;;{title};{text};-20,00;EUR;;;;;")])
        };
        import_file(&mut connection, file("Cinema", "Karte", "A1 Giro").as_bytes()).unwrap();
        let other = import_file(&mut connection, file("Theatre", "Lastschrift", "B2 Giro").as_bytes()).unwrap();
        assert_eq!((counts(&other), &other["warnings"]), ([1, 1, 0], &json!([])));
        let again = import_file(&mut connection, file("Cinema", "Karte", "A1 Giro").as_bytes()).unwrap();
        assert_eq!(counts(&again), [1, 0, 1]);
    }

    /// Only incoming money, and no IBAN of the account: the database does not say which side is the account itself.
    #[test]
    fn money_that_only_comes_in_is_recognised_from_every_source() {
        let mut connection = test_connection();
        run(&mut connection, "set_account", json!({ "name": "Main" })).unwrap();
        let line = "02.12.2026;02.12.2026;Employer;;;Gehalt;Lohn;20,00;EUR;;;;;".to_string();
        import_file(&mut connection, csv_of(OWN, &[line]).as_bytes()).unwrap();
        let row = json!([{ "date": "2026-12-02", "amount": 20, "counterparty": "Employer" }]);
        let line = ":61:2612021202C20,00NTRFNONREF\n:86:166?00GEHALT?20SVWZ+Lohn?32Employer".to_string();
        let again = [
            import(&mut connection, row),
            import_file(&mut connection, mt940_of("12345678/0000000001", &[line]).as_bytes()).unwrap(),
        ];
        for again in again {
            assert_eq!((counts(&again), &again["warnings"]), ([1, 0, 1], &json!([])));
        }
    }

    /// Main has the IBAN, or it is known from its statement. Bills has none.
    #[rstest]
    #[case::entered(true, OWN)]
    #[case::from_its_statement(false, OWN)]
    #[case::bank_code_and_number(true, "00000000/1")]
    fn the_file_of_another_own_account_is_refused(#[case] entered: bool, #[case] owner: &str) {
        let mut connection = if entered { database() } else { test_connection() };
        for name in ["Main", "Bills"] {
            run(&mut connection, "set_account", json!({ "name": name })).unwrap();
        }
        let content = mt940_of(owner, &[":61:2612021202D20,00NDDTNONREF\n:86:105?00KARTE?32Cinema".to_string()]);
        let into = |connection: &mut SqliteConnection, account: &str| {
            let content = STANDARD.encode(&content);
            run(connection, "import_transactions", json!({ "account": account, "content_base64": content }))
        };
        into(&mut connection, "Main").unwrap();
        let error = into(&mut connection, "Bills").unwrap_err();
        assert!(error.contains("'Main'") && error.contains("'Bills'") && !error.contains(OWN), "{error}");
        assert_eq!(stored(&mut connection).len(), 1);
        // what the user says about the account wins over what its transactions look like
        if !entered {
            run(&mut connection, "set_account", json!({ "name": "Bills", "iban": OWN })).unwrap();
            into(&mut connection, "Bills").unwrap();
            assert!(into(&mut connection, "Main").unwrap_err().contains("'Bills'"));
        }
    }

    /// Day and value date, oldest first.
    fn stored_days(connection: &mut SqliteConnection) -> Vec<(String, Option<String>)> {
        let days = transactions::table.select((transactions::booking_date, transactions::value_date));
        days.order(transactions::id).load(connection).unwrap()
    }

    /// Until January 2027, the value date in an MT940 file was stored as the booking day, and the booking day as the value
    /// date with the year of the other one. A currency that was only in `:60M:` was stored as EUR.
    #[rstest]
    #[case::day("2611301202D20,00", "60F:C261201EUR", ("2026-11-30", "2026-12-02", "EUR"), "2026-12-02")]
    #[case::new_year("2612310102D20,00", "60F:C261201EUR", ("2026-12-31", "2026-01-02", "EUR"), "2027-01-02")]
    #[case::currency("2612021202D20,00", "60M:C261201USD", ("2026-12-02", "2026-12-02", "EUR"), "2026-12-02")]
    #[case::both("2611301202D20,00", "60M:C261201USD", ("2026-11-30", "2026-12-02", "EUR"), "2026-12-02")]
    // a migration has put the days right, but it cannot know the currency
    #[case::only_days_right("2611301202D20,00", "60M:C261201USD", ("2026-12-02", "2026-11-30", "EUR"), "2026-12-02")]
    fn what_was_read_wrongly_before_is_known_and_put_right(
        #[case] line: &str,
        #[case] balance: &str,
        #[case] (day, value_date, currency): (&str, &str, &str),
        #[case] right_day: &str,
    ) {
        let content = format!(
            ":20:X\n:25:12345678/0000000001\n:{balance}2000,00\n:61:{line}NDDTNONREF\n\
             :86:105?00LASTSCHRIFT?20Miete?32Hausverwaltung\n-"
        );
        let mut connection = database();
        let known = (
            transactions::bank_account_id.eq(1),
            transactions::booking_text.eq("LASTSCHRIFT"),
            transactions::debtor_iban.eq("12345678/0000000001"),
            transactions::creditor_name.eq("Hausverwaltung"),
            transactions::amount_minor.eq(-2000),
            transactions::currency_code.eq(currency),
            transactions::booking_date.eq(day),
            transactions::value_date.eq(value_date),
        );
        diesel::insert_into(transactions::table).values(known).execute(&mut connection).unwrap();
        for updated in [1, 0] {
            let summary = import_file(&mut connection, content.as_bytes()).unwrap();
            assert_eq!((counts(&summary), &summary["updated"]), ([1, 0, 1], &json!(updated)), "{summary}");
            assert_eq!(summary["warnings"], json!([]));
        }
        assert_eq!(stored_days(&mut connection)[0].0, right_day);
        // now other sources recognise it, too
        let currency = if balance.contains("USD") { "USD" } else { "EUR" };
        let row = json!([{ "date": right_day, "amount": -20, "currency": currency, "counterparty": "Hausverwaltung" }]);
        assert_eq!(counts(&import(&mut connection, row)), [1, 0, 1]);
    }

    /// The days fit, but it is a payment to somebody else.
    #[test]
    fn swapped_days_alone_do_not_make_it_the_same_payment() {
        let mut connection = database();
        let row = |name: &str, [date, value_date]: [&str; 2]| {
            let row = json!({ "date": date, "value_date": value_date, "amount": -20, "counterparty": name });
            json!([row])
        };
        import(&mut connection, row("Cinema", ["2026-11-30", "2026-12-02"]));
        assert_eq!(counts(&import(&mut connection, row("Theatre", ["2026-12-02", "2026-11-30"]))), [1, 1, 0]);
        assert_eq!(stored_days(&mut connection)[0].0, "2026-11-30");
    }

    /// The same statement in both formats, with the account as bank code and number, a line without details, and days that
    /// differ.
    #[test]
    fn both_formats_of_a_statement_are_one() {
        let lines = [
            ":61:2611301202D50,00NDDTNONREF\n:86:105?00LASTSCHRIFT?20Strom Abschlag?21Vertrag 4711?32Stadtwerke",
            ":61:2612031203D20,00NMSCNONREF",
            ":61:2612310102C3100,00NTRFNONREF\n:86:166?00GEHALT?20Lohn?31DE88100900001234567892?32Employer",
        ];
        let mt940 = mt940_of("12345678/0000000001", &lines.map(str::to_string));
        let csv = csv_of(
            OWN,
            &[
                "02.12.2026;30.11.2026;Stadtwerke;;;Lastschrift;Strom Abschlag Vertrag 4711;-50,00;EUR;;;;;",
                "03.12.2026;03.12.2026;;;;Entgelt;;-20,00;EUR;;;;;",
                "02.01.2027;31.12.2026;Employer;DE88100900001234567892;;Gehalt;Lohn;3.100,00;EUR;;;;;",
            ]
            .map(str::to_string),
        );
        for files in [[&mt940, &csv], [&csv, &mt940]] {
            let mut connection = database();
            let added = files.map(|file| {
                let summary = import_file(&mut connection, file.as_bytes()).unwrap();
                summary["added"].as_i64().unwrap()
            });
            assert_eq!(added, [3, 0]);
            assert_eq!(
                stored(&mut connection),
                [("Stadtwerke".to_string(), -5000), (String::new(), -2000), ("Employer".to_string(), 310000)]
            );
        }
    }

    #[test]
    fn a_file_of_two_accounts_is_refused() {
        let line = || ":61:2612021202D20,00NDDTNONREF\n:86:105?00KARTE?32Cinema".to_string();
        let content = ["12345678/1", "12345678/2"].map(|own| mt940_of(own, &[line()])).join("\n");
        let error = import_file(&mut database(), content.as_bytes()).unwrap_err();
        assert!(error.contains("several accounts"), "{error}");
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
