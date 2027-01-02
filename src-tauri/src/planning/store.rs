//! Reading the plan from the database and writing single entries.

use std::collections::{
    BTreeMap,
    HashMap,
    HashSet,
};

use diesel::{
    prelude::*,
    sqlite::SqliteConnection,
};
use serde::{
    de::DeserializeOwned,
    Serialize,
};
use serde_json::{
    Map,
    Value,
};

use super::{
    bookings::{
        self,
        Booking,
    },
    inputs::*,
    model::*,
    names::checked_iban,
    plan::*,
    types::*,
};
use crate::schema::*;

pub type Result<T> = std::result::Result<T, String>;

pub(super) fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

// --- reading -----------------------------------------------------------------------------------------------------------

macro_rules! rows {
    ($connection:expr, $table:ident, $type:ty, $($order:expr),+) => {
        $table::table
            .select(($table::id, <$type>::as_select()))
            .order(($($order),+,))
            .load::<(i32, $type)>($connection)
            .map(|rows| rows.into_iter().map(Row::from).collect::<Vec<_>>())
            .map_err(text)
    };
}

pub fn load(connection: &mut SqliteConnection, today: Day) -> Result<Plan> {
    let mut accounts = accounts(connection)?;
    let positions = positions(connection)?;
    balances_from_positions(&mut accounts, &positions);

    // also those of hidden accounts can show that a booking is a transfer
    let mut bookings = bookings::load(connection, &accounts)?;
    balances_from_bookings(&mut accounts, &bookings);
    accounts.retain(|account| !account.hidden);
    let visible: HashSet<i32> = accounts.iter().map(|account| account.id).collect();
    bookings.retain(|booking| visible.contains(&booking.account_id));

    let mut goals = rows!(connection, goals, Goal, goals::id)?;
    goals.sort_by_key(|goal| (goal.kind, goal.position.unwrap_or(i32::MAX)));

    Ok(Plan {
        today,
        items: rows!(connection, budget_items, BudgetItem, budget_items::sort_order, budget_items::id)?,
        pots: pots(connection)?,
        positions: positions.into_iter().filter(|position| visible.contains(&position.account_id)).collect(),
        accounts,
        securities: rows!(connection, securities, Security, securities::id)?,
        holdings: fund_holdings::table
            .select((fund_holdings::security_id, Holding::as_select()))
            .order(fund_holdings::id)
            .load::<(i32, Holding)>(connection)
            .map_err(text)?
            .into_iter()
            .map(|(security_id, holding)| FundHolding { security_id, holding })
            .collect(),
        assets: rows!(connection, assets, Asset, assets::group_name, assets::value_minor.desc(), assets::id)?,
        goals,
        tax_allowances: rows!(
            connection,
            tax_allowances,
            TaxAllowance,
            tax_allowances::year.desc(),
            tax_allowances::institution
        )?,
        evaluations: evaluations(connection)?,
        settings: settings(connection)?,
        bookings,
        found: Default::default(),
    })
}

/// All accounts, also those that only come from a bank connection, with every balance known.
pub(super) fn accounts(connection: &mut SqliteConnection) -> Result<Vec<Row<Account>>> {
    type Details = (
        AccountKind,
        Option<String>,
        bool,
        bool,
        bool,
        Option<f64>,
        Option<Money>,
        Option<Day>,
        Option<String>,
    );

    let mut balances = transaction_balances(connection)?;
    for (account_id, date, amount, source) in account_balances::table
        .select((
            account_balances::bank_account_id,
            account_balances::date,
            account_balances::balance_minor,
            account_balances::source,
        ))
        .load::<(i32, Day, Money, String)>(connection)
        .map_err(text)?
    {
        balances.entry(account_id).or_default().insert(date, (amount, source));
    }

    let found = bank_accounts::table
        .left_join(account_details::table)
        .filter(bank_accounts::deleted_at.is_null())
        .select((
            bank_accounts::id,
            bank_accounts::name,
            bank_accounts::iban,
            (
                account_details::kind,
                account_details::institution,
                account_details::emergency_fund,
                account_details::shared,
                account_details::hidden,
                account_details::interest_rate,
                account_details::monthly_payment_minor,
                account_details::payment_from,
                account_details::note,
            )
                .nullable(),
        ))
        .order(bank_accounts::id)
        .load::<(i32, String, Option<String>, Option<Details>)>(connection)
        .map_err(text)?;

    Ok(found
        .into_iter()
        .map(|(id, name, iban, details)| {
            let mut account = Account { name, iban, ..Default::default() };
            if let Some(details) = details {
                (
                    account.kind,
                    account.institution,
                    account.emergency_fund,
                    account.shared,
                    account.hidden,
                    account.interest_rate,
                    account.monthly_payment,
                    account.payment_from,
                    account.note,
                ) = details;
            }
            account.balances = balances
                .remove(&id)
                .unwrap_or_default()
                .into_iter()
                .map(|(date, (amount, source))| Balance { date, amount, source })
                .collect();
            Row { id, data: account }
        })
        .collect())
}

type Balances = HashMap<i32, BTreeMap<Day, (Money, String)>>;

/// Statements often carry the balance after each booking; the last one of a day counts. Bookings in other currencies
/// are left out, their balance is not in euros.
fn transaction_balances(connection: &mut SqliteConnection) -> Result<Balances> {
    let mut days = BTreeMap::<(i32, Day), Vec<(i64, i64)>>::new();
    for (account_id, date, amount, balance) in transactions::table
        .filter(transactions::balance_after_minor.is_not_null())
        .filter(transactions::deleted_at.is_null())
        .filter(transactions::currency_code.eq("EUR"))
        .select((
            transactions::bank_account_id,
            transactions::booking_date,
            transactions::amount_minor,
            transactions::balance_after_minor.assume_not_null(),
        ))
        .order((transactions::booking_date, transactions::id))
        .load::<(i32, String, i32, i32)>(connection)
        .map_err(text)?
    {
        // foreign date formats are skipped rather than guessed
        if let Some(Ok(date)) = date.get(..10).map(str::parse::<Day>) {
            days.entry((account_id, date)).or_default().push((amount.into(), balance.into()));
        }
    }

    let mut balances = Balances::new();
    for ((account_id, date), bookings) in days {
        let of_account = balances.entry(account_id).or_default();
        let before = of_account.last_key_value().map(|(_, (amount, _))| *amount);
        let closing = Money(closing_balance(&bookings, before));
        of_account.insert(date, (closing, "transactions".to_string()));
    }
    Ok(balances)
}

/// Files list the bookings of a day in either order. The last one is the one after which no other goes on: each booking
/// starts from its balance minus its amount.
fn closing_balance(bookings: &[(i64, i64)], before: Option<Money>) -> i64 {
    let mut open: Vec<i64> = bookings.iter().map(|(_, balance)| *balance).collect();
    for (amount, balance) in bookings {
        if let Some(index) = open.iter().position(|open| *open == balance - amount) {
            open.swap_remove(index);
        }
    }
    let unchanged = before.filter(|before| bookings.iter().any(|(_, balance)| Money(*balance) == *before));
    match (open.as_slice(), unchanged) {
        ([closing], _) => *closing,
        // the day ends where it began
        ([], Some(before)) => before.0,
        _ => bookings.last().map(|(_, balance)| *balance).unwrap_or_default(),
    }
}

/// Bookings say what was on an account before its first balance and between two of them. Only up to the latest balance,
/// which stays the last word. A depot is left out because its value also changes without a booking, and so are accounts
/// with other currencies.
fn balances_from_bookings(accounts: &mut [Row<Account>], bookings: &[Booking]) {
    let mut days = HashMap::<i32, BTreeMap<Day, Money>>::new();
    for booking in bookings {
        *days.entry(booking.account_id).or_default().entry(booking.day).or_default() += booking.amount;
    }
    for booking in bookings.iter().filter(|booking| !booking.in_euros()) {
        days.remove(&booking.account_id);
    }
    for account in accounts.iter_mut().filter(|account| !matches!(account.kind, AccountKind::Depot | AccountKind::Crypto)) {
        if let Some(days) = days.get(&account.id) {
            account.data.balances = with_days_between(std::mem::take(&mut account.data.balances), days);
        }
    }
}

/// `days` has what was booked on each day. Also adds the day before the first booking: with zero, the account was new.
fn with_days_between(known: Vec<Balance>, days: &BTreeMap<Day, Money>) -> Vec<Balance> {
    let (Some(first), Some(last)) = (known.first(), known.last()) else { return known };
    let mut amounts = BTreeMap::new();

    let mut amount = first.amount;
    for (day, booked) in days.range(..=first.date).rev() {
        amounts.insert(*day, amount);
        amount = amount - *booked;
        amounts.insert(day.add_days(-1), amount);
    }
    let mut after = known.iter().peekable();
    for (day, booked) in days.range(first.date..last.date) {
        while let Some(balance) = after.next_if(|balance| balance.date <= *day) {
            amount = balance.amount;
        }
        // a balance already has the bookings of its day
        if known.binary_search_by_key(day, |balance| balance.date).is_err() {
            amount += *booked;
            amounts.insert(*day, amount);
        }
    }

    let counted = amounts.into_iter().map(|(date, amount)| Balance { date, amount, source: "transactions".to_string() });
    let mut balances: BTreeMap<Day, Balance> = counted.map(|balance| (balance.date, balance)).collect();
    balances.extend(known.into_iter().map(|balance| (balance.date, balance)));
    balances.into_values().collect()
}

/// A depot without a recorded balance is worth what is in it.
fn balances_from_positions(accounts: &mut [Row<Account>], positions: &[Row<Position>]) {
    for account in accounts.iter_mut().filter(|account| account.balances.is_empty()) {
        let held = positions.iter().filter(|position| position.account_id == account.id);
        if let Some(date) = held.clone().map(|position| position.as_of).max() {
            let amount = held.map(|position| position.value).sum();
            account.data.balances.push(Balance { date, amount, source: "positions".to_string() });
        }
    }
}

pub(super) fn positions(connection: &mut SqliteConnection) -> Result<Vec<Row<Position>>> {
    Ok(positions::table
        .select((
            positions::id,
            positions::bank_account_id,
            positions::security_id,
            positions::quantity,
            positions::value_minor,
            positions::as_of,
            positions::emergency_fund,
        ))
        .order(positions::id)
        .load::<(i32, i32, i32, Option<f64>, Money, Day, bool)>(connection)
        .map_err(text)?
        .into_iter()
        .map(|(id, account_id, security_id, quantity, value, as_of, emergency_fund)| Row {
            id,
            data: Position { account_id, security_id, quantity, value, as_of, emergency_fund },
        })
        .collect())
}

fn pots(connection: &mut SqliteConnection) -> Result<Vec<Row<Pot>>> {
    Ok(pots::table
        .left_join(bank_accounts::table)
        .select((
            pots::id,
            pots::name,
            pots::group_name,
            bank_accounts::name.nullable(),
            pots::cap_minor,
            pots::note,
        ))
        .order(pots::id)
        .load::<(i32, String, Option<String>, Option<String>, Option<Money>, Option<String>)>(connection)
        .map_err(text)?
        .into_iter()
        .map(|(id, name, group, account, cap, note)| Row { id, data: Pot { name, group, account, cap, note } })
        .collect())
}

fn evaluations(connection: &mut SqliteConnection) -> Result<Vec<Evaluation>> {
    type Found = (String, String, Option<String>, Day, Option<Day>, Option<Day>, String, Option<String>);

    evaluations::table
        .order((evaluations::as_of.desc(), evaluations::key))
        .load::<Found>(connection)
        .map_err(text)?
        .into_iter()
        .map(|(key, title, status, as_of, period_from, period_to, figures, note)| {
            let figures = serde_json::from_str(&figures).map_err(|error| format!("evaluation {key}: {error}"))?;
            Ok(Evaluation { key, title, status, as_of, period_from, period_to, figures, note })
        })
        .collect()
}

pub(super) fn settings(connection: &mut SqliteConnection) -> Result<Settings> {
    let saved = planning_settings::table
        .select((planning_settings::key, planning_settings::value_json))
        .load::<(String, String)>(connection)
        .map_err(text)?
        .into_iter()
        .map(|(key, value)| Ok((key, serde_json::from_str(&value).map_err(text)?)))
        .collect::<Result<Map<String, Value>>>()?;
    parse(Value::Object(saved), "settings")
}

// --- writing -----------------------------------------------------------------------------------------------------------

/// Change the given fields of an entry and keep the rest; null clears a field. A new entry starts from the defaults.
pub(super) fn patch<T: Serialize + DeserializeOwned>(
    current: Option<&T>,
    changes: Map<String, Value>,
    what: &str,
) -> Result<T> {
    let mut entry = match current.map(serde_json::to_value).transpose().map_err(text)? {
        Some(Value::Object(entry)) => entry,
        _ => Map::new(),
    };
    for (key, value) in changes {
        if value.is_null() {
            entry.remove(&key);
        } else {
            entry.insert(key, value);
        }
    }
    parse(Value::Object(entry), what)
}

pub(super) fn parse<T: DeserializeOwned>(value: Value, what: &str) -> Result<T> {
    serde_json::from_value(value).map_err(|error| format!("{what}: {error}"))
}

/// Insert or update a row of a table whose struct is its changeset.
macro_rules! save_row {
    ($connection:expr, $table:ident, $id:expr, $data:expr) => {
        match $id {
            Some(id) => diesel::update($table::table.find(id))
                .set($data)
                .execute($connection)
                .map_err(text)
                .and_then(|changed| if changed == 1 { Ok(id) } else { Err(unknown(stringify!($table), id)) }),
            None => diesel::insert_into($table::table)
                .values($data)
                .returning($table::id)
                .get_result::<i32>($connection)
                .map_err(text),
        }
    };
}

fn unknown(what: &str, id: i32) -> String {
    format!("there is no entry {id} in {what}")
}

fn find<'a, T>(rows: &'a [Row<T>], id: Option<i32>, what: &str) -> Result<Option<&'a Row<T>>> {
    match id {
        Some(id) => rows.iter().find(|row| row.id == id).map(Some).ok_or_else(|| unknown(what, id)),
        None => Ok(None),
    }
}

/// A new price is a new version of the item, see `change_from`: one ends the day before the next one starts.
fn version_before<'a>(all: &'a [Row<BudgetItem>], item: &Row<BudgetItem>) -> Result<Option<&'a Row<BudgetItem>>> {
    let Some(start) = item.valid_from else { return Ok(None) };
    linked(all.iter().filter(|other| other.valid_to == Some(start.add_days(-1))), item)
}

fn version_after<'a>(all: &'a [Row<BudgetItem>], item: &Row<BudgetItem>) -> Result<Option<&'a Row<BudgetItem>>> {
    let Some(end) = item.valid_to else { return Ok(None) };
    linked(all.iter().filter(|other| other.valid_from == Some(end.add_days(1))), item)
}

/// Versions have the same name and place in the list. The place only matters if several items have the same name.
fn linked<'a>(
    neighbours: impl Iterator<Item = &'a Row<BudgetItem>>,
    item: &Row<BudgetItem>,
) -> Result<Option<&'a Row<BudgetItem>>> {
    let named: Vec<_> = neighbours.filter(|other| same_name(&other.name, &item.name)).collect();
    let placed: Vec<_> = named.iter().filter(|other| other.sort_order == item.sort_order).collect();
    match (placed.as_slice(), named.as_slice()) {
        ([version], _) => Ok(Some(version)),
        ([], [version]) => Ok(Some(version)),
        ([], []) => Ok(None),
        _ => Err(format!("there are several items named '{}' that change on the same day, rename one first", item.name)),
    }
}

fn versions_after<'a>(all: &'a [Row<BudgetItem>], item: &Row<BudgetItem>) -> Result<Vec<&'a Row<BudgetItem>>> {
    let mut found = Vec::new();
    let mut next = version_after(all, item)?;
    while let Some(version) = next {
        found.push(version);
        next = version_after(all, version)?;
    }
    Ok(found)
}

fn versions_before<'a>(all: &'a [Row<BudgetItem>], item: &Row<BudgetItem>) -> Result<Vec<&'a Row<BudgetItem>>> {
    let mut found = Vec::new();
    let mut next = version_before(all, item)?;
    while let Some(version) = next {
        found.push(version);
        next = version_before(all, version)?;
    }
    Ok(found)
}

/// Create or change a budget item. With `change_from` the old version ends the day before and a new one starts, so past
/// months keep their figures. The versions of an item never overlap: a moved start moves the end of the version before,
/// and a changed end is the end of the item, without later versions.
pub fn set_budget_item(
    connection: &mut SqliteConnection,
    id: Option<i32>,
    change_from: Option<Day>,
    changes: Map<String, Value>,
) -> Result<Saved> {
    connection.transaction::<_, Failure, _>(|connection| {
        let all = rows!(connection, budget_items, BudgetItem, budget_items::id)?;
        let current = find(&all, id, "the budget")?;
        let ordered = changes.contains_key("sort_order");
        let only_ends = changes.len() == 1 && changes.contains_key("valid_to");
        let mut item: BudgetItem = patch(current.map(|row| &row.data), changes, "budget item")?;
        item.pot = item.pot.map(|pot| known_pot(connection, &pot)).transpose()?;

        let Some(current) = current else {
            if change_from.is_some() {
                return Err(Failure("change_from needs the id of an existing item".to_string()));
            }
            if !ordered {
                item.sort_order = all.iter().map(|other| other.sort_order + 10).max().unwrap_or_default();
            }
            item.check()?;
            return Ok(Saved { id: save_row!(connection, budget_items, None::<i32>, &item)? });
        };

        // name, place and payee are those of the item, not of one version
        let moved = item.name != current.name || item.sort_order != current.sort_order;
        let (before, after) = match (versions_before(&all, current), versions_after(&all, current)) {
            (Ok(before), Ok(after)) => (before, after),
            // with its new name it is clear again what belongs together
            _ if moved && change_from.is_none() => (Vec::new(), Vec::new()),
            (Err(problem), _) | (_, Err(problem)) => return Err(Failure(problem)),
        };
        let mut others: Vec<Row<BudgetItem>> = before.iter().map(|version| (*version).clone()).collect();
        // a whole item that is written back with the end it has does not end there
        if item.valid_to == current.valid_to && !only_ends {
            others.extend(after.iter().map(|version| (*version).clone()));
        } else {
            for version in after {
                diesel::delete(budget_items::table.find(version.id)).execute(connection)?;
            }
        }

        // a change after the start splits the version, otherwise the version itself changes
        let mut split = None;
        if let Some(start) = change_from {
            // otherwise both versions would count in the budget of that month
            if start != start.month().first() {
                return Err(Failure("change_from has to be the first day of a month".to_string()));
            }
            if current.valid_to.is_some_and(|to| to < start) {
                return Err(Failure(format!("{} already ended before {start}", current.name)));
            }
            item.valid_from = Some(start);
            if current.valid_from.is_none_or(|from| from < start) {
                split = Some(Row {
                    id: current.id,
                    data: BudgetItem { valid_to: Some(start.add_days(-1)), ..current.data.clone() },
                });
            }
        }
        item.check()?;
        if let (None, Some(previous), true) = (&split, others.first_mut(), item.valid_from != current.valid_from) {
            // `before` starts with the version right before this one
            if before.first().is_some_and(|version| version.id == previous.id) {
                let start = item.valid_from.filter(|start| previous.valid_from.is_none_or(|from| from < *start));
                let start = start.ok_or_else(|| {
                    format!("{} has an earlier version until {}, delete that one first", item.name, show(previous.valid_to))
                })?;
                previous.data.valid_to = Some(start.add_days(-1));
            }
        }

        let id = split.is_none().then_some(current.id);
        others.extend(split);
        for mut version in others {
            version.data.name.clone_from(&item.name);
            version.data.sort_order = item.sort_order;
            version.data.payee.clone_from(&item.payee);
            save_row!(connection, budget_items, Some(version.id), &version.data)?;
        }
        Ok(Saved { id: save_row!(connection, budget_items, id, &item)? })
    })
    .map_err(|failure| failure.0)
}

fn show(day: Option<Day>) -> String {
    day.map(|day| day.to_string()).unwrap_or_default()
}

/// The name as it is written in the list of pots. A pot that only an item names is added to the list.
pub(super) fn known_pot(connection: &mut SqliteConnection, name: &str) -> Result<String> {
    let known = pots(connection)?.into_iter().find(|pot| same_name(&pot.name, name));
    match known {
        Some(pot) => Ok(pot.data.name),
        None => {
            save_pot(connection, None, &Pot { name: name.trim().to_string(), ..Default::default() })?;
            Ok(name.trim().to_string())
        }
    }
}

pub fn set_asset(connection: &mut SqliteConnection, id: Option<i32>, mut changes: Map<String, Value>) -> Result<Saved> {
    let all = rows!(connection, assets, Asset, assets::id)?;
    let current = find(&all, id, "assets")?;
    // a value without a date is today's value
    if changes.contains_key("value") && !changes.contains_key("as_of") {
        changes.insert("as_of".to_string(), Day::today().to_string().into());
    }
    let asset: Asset = patch(current.map(|row| &row.data), changes, "asset")?;
    check_asset(&asset)?;
    Ok(Saved { id: save_row!(connection, assets, id, &asset)? })
}

pub(super) fn check_asset(asset: &Asset) -> Result<()> {
    if asset.name.trim().is_empty() || asset.group.trim().is_empty() {
        return Err("an asset needs a name and a group".to_string());
    }
    if !(0.0..=1.0).contains(&asset.yearly_loss_rate) {
        return Err(format!("{}: yearly_loss_rate must be a fraction, e.g. 0.15", asset.name));
    }
    Ok(())
}

pub fn set_goal(connection: &mut SqliteConnection, id: Option<i32>, changes: Map<String, Value>) -> Result<Saved> {
    let all = rows!(connection, goals, Goal, goals::id)?;
    let current = find(&all, id, "goals")?;
    let goal: Goal = patch(current.map(|row| &row.data), changes, "goal")?;
    check_goal(&goal)?;
    Ok(Saved { id: save_row!(connection, goals, id, &goal)? })
}

pub(super) fn check_goal(goal: &Goal) -> Result<()> {
    if goal.text.trim().is_empty() {
        return Err("a goal needs a text".to_string());
    }
    if goal.metric.is_some() && goal.target.is_none() {
        return Err(format!("{}: a goal with a metric needs a target", goal.text));
    }
    if goal.kind == GoalKind::Milestone && goal.target.is_none() {
        return Err(format!("{}: a milestone needs a target", goal.text));
    }
    Ok(())
}

pub fn set_tax_allowance(
    connection: &mut SqliteConnection,
    year: i32,
    institution: &str,
    changes: Map<String, Value>,
) -> Result<Saved> {
    let all = rows!(connection, tax_allowances, TaxAllowance, tax_allowances::id)?;
    let current = all.iter().find(|row| row.year == year && same_name(&row.institution, institution));
    let allowance: TaxAllowance = patch(current.map(|row| &row.data), changes, "tax allowance")?;
    Ok(Saved { id: save_row!(connection, tax_allowances, current.map(|row| row.id), &allowance)? })
}

pub fn set_evaluation(connection: &mut SqliteConnection, evaluation: &Evaluation) -> Result<()> {
    let figures = serde_json::to_string(&evaluation.figures).map_err(text)?;
    diesel::replace_into(evaluations::table)
        .values((
            evaluations::key.eq(&evaluation.key),
            evaluations::title.eq(&evaluation.title),
            evaluations::status.eq(&evaluation.status),
            evaluations::as_of.eq(evaluation.as_of),
            evaluations::period_from.eq(evaluation.period_from),
            evaluations::period_to.eq(evaluation.period_to),
            evaluations::figures_json.eq(figures),
            evaluations::note.eq(&evaluation.note),
        ))
        .execute(connection)
        .map_err(text)?;
    Ok(())
}

pub fn delete_evaluation(connection: &mut SqliteConnection, key: &str) -> Result<()> {
    match diesel::delete(evaluations::table.find(key)).execute(connection).map_err(text)? {
        0 => Err(format!("there is no evaluation '{key}'")),
        _ => Ok(()),
    }
}

pub fn set_settings(connection: &mut SqliteConnection, changes: Map<String, Value>) -> Result<Settings> {
    let keys: Vec<String> = changes.keys().cloned().collect();
    let updated: Settings = patch(Some(&settings(connection)?), changes, "settings")?;
    updated.check()?;
    let values = serde_json::to_value(&updated).map_err(text)?;
    for key in keys {
        // a cleared setting goes back to its default
        diesel::delete(planning_settings::table.find(&key)).execute(connection).map_err(text)?;
        if let Some(value) = values.get(&key) {
            diesel::insert_into(planning_settings::table)
                .values((planning_settings::key.eq(&key), planning_settings::value_json.eq(value.to_string())))
                .execute(connection)
                .map_err(text)?;
        }
    }
    settings(connection)
}

/// Id of an account by name, also if it is hidden.
pub(super) fn account_id(connection: &mut SqliteConnection, name: &str) -> Result<Option<i32>> {
    let found: Vec<i32> = bank_accounts::table
        .filter(bank_accounts::deleted_at.is_null())
        .select((bank_accounts::id, bank_accounts::name))
        .load::<(i32, String)>(connection)
        .map_err(text)?
        .into_iter()
        .filter(|(_, other)| same_name(other, name))
        .map(|(id, _)| id)
        .collect();
    match found[..] {
        [] => Ok(None),
        [id] => Ok(Some(id)),
        _ => Err(format!("there are several accounts named '{name}', rename one first")),
    }
}

/// Id and name of an account by either of them, also if it is hidden.
pub(super) fn account_called(connection: &mut SqliteConnection, called: &NameOrId) -> Result<(i32, String)> {
    let id = match account_id(connection, &called.0)? {
        Some(id) => Some(id),
        None => called.0.trim().parse().ok(),
    };
    let found = id.map(|id| {
        let account = bank_accounts::table.find(id).filter(bank_accounts::deleted_at.is_null());
        account.select((bank_accounts::id, bank_accounts::name)).first(connection).optional().map_err(text)
    });
    found.transpose()?.flatten().ok_or_else(|| format!("there is no account '{called}', create it with set_account"))
}

pub(super) fn known_account(connection: &mut SqliteConnection, name: &str) -> Result<i32> {
    account_id(connection, name)?.ok_or_else(|| format!("there is no account named '{name}'"))
}

/// Create an account or change what planning knows about it. Given balances are added to the known ones.
pub fn set_account(
    connection: &mut SqliteConnection,
    id: Option<i32>,
    mut changes: Map<String, Value>,
) -> Result<Saved> {
    connection.transaction::<_, Failure, _>(|connection| {
        let id = match (id, changes.get("name").and_then(Value::as_str)) {
            (Some(id), _) => Some(id),
            (None, Some(name)) => account_id(connection, name)?,
            (None, None) => return Err(Failure("the name of the account is missing".to_string())),
        };
        let balances = changes.remove("balances").unwrap_or_else(|| Value::Array(Vec::new()));
        let balances: Vec<Balance> = parse(balances, "balances")?;
        let all = accounts(connection)?;
        let current = find(&all, id, "accounts")?;
        let removes_iban = changes.get("iban").is_some_and(Value::is_null);
        let mut account: Account = patch(current.map(|row| &row.data), changes, "account")?;
        if account.iban.as_ref() != current.and_then(|row| row.iban.as_ref()) {
            account.iban = account.iban.map(|iban| own_iban(&all, id, &iban)).transpose()?;
        }
        check_loan(&account, account.balances.iter().chain(&balances))?;
        if let Some(old) = current.filter(|old| old.name != account.name) {
            if all.iter().any(|other| other.id != old.id && same_name(&other.name, &account.name)) {
                return Err(Failure(format!("there is already an account named '{}'", account.name.trim())));
            }
            if settings(connection)?.reserve_account.is_some_and(|name| same_name(&name, &old.name)) {
                let name = account.name.trim().to_string();
                set_settings(connection, Map::from_iter([("reserve_account".to_string(), name.into())]))?;
            }
        }
        let id = save_account(connection, id, &account)?;
        if removes_iban {
            diesel::update(bank_accounts::table.find(id)).set(bank_accounts::iban.eq(None::<String>)).execute(connection)?;
        }
        for balance in &balances {
            save_balance(connection, id, balance)?;
        }
        Ok(Saved { id })
    })
    .map_err(|failure| failure.0)
}

/// A typing error would hide every transfer to the account, and two accounts cannot have the same IBAN.
fn own_iban(all: &[Row<Account>], id: Option<i32>, iban: &str) -> Result<String> {
    let iban = checked_iban(iban).ok_or("this is not a valid IBAN, please check it")?;
    let same = |other: &&Row<Account>| other.iban.as_deref().and_then(checked_iban).as_ref() == Some(&iban);
    match all.iter().filter(|other| Some(other.id) != id).find(same) {
        Some(other) => Err(format!("this is already the IBAN of '{}'", other.name)),
        None => Ok(iban),
    }
}

/// Writes name and details, not the balances. An IBAN that is not given stays.
pub(super) fn save_account(connection: &mut SqliteConnection, id: Option<i32>, account: &Account) -> Result<i32> {
    let name = account.name.trim();
    if name.is_empty() {
        return Err("the name of the account is missing".to_string());
    }
    let id = match id {
        Some(id) => diesel::update(bank_accounts::table.find(id))
            .set(bank_accounts::name.eq(name))
            .execute(connection)
            .map(|_| id),
        None => diesel::insert_into(bank_accounts::table)
            .values((bank_accounts::name.eq(name), bank_accounts::currency_code.eq("EUR")))
            .returning(bank_accounts::id)
            .get_result(connection),
    }
    .map_err(text)?;
    if let Some(iban) = &account.iban {
        diesel::update(bank_accounts::table.find(id))
            .set(bank_accounts::iban.eq(iban))
            .execute(connection)
            .map_err(text)?;
    }
    diesel::replace_into(account_details::table)
        .values((
            account_details::bank_account_id.eq(id),
            account_details::kind.eq(account.kind),
            account_details::institution.eq(&account.institution),
            account_details::emergency_fund.eq(account.emergency_fund),
            account_details::shared.eq(account.shared),
            account_details::hidden.eq(account.hidden),
            account_details::interest_rate.eq(account.interest_rate),
            account_details::monthly_payment_minor.eq(account.monthly_payment),
            account_details::payment_from.eq(account.payment_from),
            account_details::note.eq(&account.note),
        ))
        .execute(connection)
        .map_err(text)?;
    Ok(id)
}

pub(super) fn save_balance(connection: &mut SqliteConnection, account_id: i32, balance: &Balance) -> Result<()> {
    diesel::replace_into(account_balances::table)
        .values((
            account_balances::bank_account_id.eq(account_id),
            account_balances::date.eq(balance.date),
            account_balances::balance_minor.eq(balance.amount),
            account_balances::source.eq(&balance.source),
        ))
        .execute(connection)
        .map_err(text)?;
    Ok(())
}

/// What is owed is negative. A positive balance would add the debt to the wealth.
pub(super) fn check_loan<'a>(account: &Account, mut balances: impl Iterator<Item = &'a Balance>) -> Result<()> {
    if account.kind == AccountKind::Loan && balances.any(|balance| balance.amount > Money::ZERO) {
        return Err(format!("{} is a loan: enter what is still owed as a negative balance", account.name));
    }
    Ok(())
}

pub fn set_balance(connection: &mut SqliteConnection, input: SetBalanceInput) -> Result<Saved> {
    let id = known_account(connection, &input.account)?;
    let date = input.date.unwrap_or_else(Day::today);
    let balance = Balance { date, amount: input.amount, source: "manual".to_string() };
    if let Some(account) = accounts(connection)?.iter().find(|account| account.id == id) {
        check_loan(account, std::iter::once(&balance))?;
    }
    save_balance(connection, id, &balance)?;
    Ok(Saved { id })
}

pub fn set_pot(connection: &mut SqliteConnection, id: Option<i32>, changes: Map<String, Value>) -> Result<Saved> {
    let all = pots(connection)?;
    let id = id.or_else(|| {
        let name = changes.get("name").and_then(Value::as_str)?;
        all.iter().find(|pot| same_name(&pot.name, name)).map(|pot| pot.id)
    });
    let current = find(&all, id, "pots")?;
    let pot: Pot = patch(current.map(|row| &row.data), changes, "pot")?;
    if all.iter().any(|other| Some(other.id) != id && same_name(&other.name, &pot.name)) {
        return Err(format!("there is already a pot named '{}'", pot.name.trim()));
    }
    connection
        .transaction::<_, Failure, _>(|connection| {
            if let Some(old) = current.filter(|old| old.name != pot.name) {
                rename_pot(connection, &old.name, Some(pot.name.trim()))?;
            }
            Ok(Saved { id: save_pot(connection, id, &pot)? })
        })
        .map_err(|failure| failure.0)
}

pub(super) fn save_pot(connection: &mut SqliteConnection, id: Option<i32>, pot: &Pot) -> Result<i32> {
    if pot.name.trim().is_empty() {
        return Err("the name of the pot is missing".to_string());
    }
    let account = pot.account.as_deref().map(|name| known_account(connection, name)).transpose()?;
    let values = (
        pots::name.eq(pot.name.trim()),
        pots::group_name.eq(&pot.group),
        pots::bank_account_id.eq(account),
        pots::cap_minor.eq(pot.cap),
        pots::note.eq(&pot.note),
    );
    match id {
        Some(id) => diesel::update(pots::table.find(id)).set(values).execute(connection).map(|_| id),
        None => diesel::insert_into(pots::table).values(values).returning(pots::id).get_result(connection),
    }
    .map_err(text)
}

/// Id of a security by ISIN, or by name if it has none. Creates it if it is new.
pub(super) fn save_security(connection: &mut SqliteConnection, security: &Security) -> Result<i32> {
    let all = rows!(connection, securities, Security, securities::id)?;
    let known = match &security.isin {
        Some(isin) => all.iter().find(|row| row.isin.as_deref() == Some(isin)),
        None => all.iter().find(|row| row.isin.is_none() && same_name(&row.name, &security.name)),
    };
    save_row!(connection, securities, known.map(|row| row.id), security)
}

pub(super) fn security_by_isin(connection: &mut SqliteConnection, isin: &str) -> Result<Option<Row<Security>>> {
    let all = rows!(connection, securities, Security, securities::id)?;
    Ok(all.into_iter().find(|row| row.isin.as_deref() == Some(isin)))
}

pub(super) fn save_position(connection: &mut SqliteConnection, position: &Position) -> Result<i32> {
    diesel::replace_into(positions::table)
        .values((
            positions::bank_account_id.eq(position.account_id),
            positions::security_id.eq(position.security_id),
            positions::quantity.eq(position.quantity),
            positions::value_minor.eq(position.value),
            positions::as_of.eq(position.as_of),
            positions::emergency_fund.eq(position.emergency_fund),
        ))
        .returning(positions::id)
        .get_result(connection)
        .map_err(text)
}

pub fn set_position(connection: &mut SqliteConnection, input: SetPositionInput) -> Result<Saved> {
    connection
        .transaction::<_, Failure, _>(|connection| {
            let account_id = known_account(connection, &input.account)?;
            let isin = input.isin.as_deref().map(check_isin).transpose()?;
            let all = rows!(connection, securities, Security, securities::id)?;
            let known = all.iter().find(|row| match (&isin, &input.name) {
                (Some(isin), _) => row.isin.as_ref() == Some(isin),
                (None, Some(name)) => same_name(&row.name, name),
                (None, None) => false,
            });
            let security = match known {
                Some(known) => Security {
                    name: input.name.clone().unwrap_or_else(|| known.name.clone()),
                    kind: input.kind.unwrap_or(known.kind),
                    ..known.data.clone()
                },
                None => Security {
                    isin,
                    name: input.name.clone().ok_or("a new security needs a name")?,
                    kind: input.kind.ok_or("a new security needs a kind, e.g. stock or fund")?,
                    ..Default::default()
                },
            };
            let security_id = save_row!(connection, securities, known.map(|row| row.id), &security)?;
            let before = positions(connection)?
                .into_iter()
                .find(|position| position.account_id == account_id && position.security_id == security_id);
            let position = Position {
                account_id,
                security_id,
                quantity: input.quantity.or_else(|| before.as_ref().and_then(|position| position.quantity)),
                value: input.value,
                as_of: input.as_of.unwrap_or_else(Day::today),
                emergency_fund: input
                    .emergency_fund
                    .unwrap_or_else(|| before.as_ref().is_some_and(|position| position.emergency_fund)),
            };
            Ok(Saved { id: save_position(connection, &position)? })
        })
        .map_err(|failure| failure.0)
}

/// An ISIN in upper case, if its check digit is right.
pub(super) fn check_isin(isin: &str) -> Result<String> {
    let isin = isin.trim().to_uppercase();
    let wrong = || format!("'{isin}' is not a valid ISIN");
    if isin.len() != 12
        || !isin.bytes().all(|byte| byte.is_ascii_alphanumeric())
        || !isin.bytes().take(2).all(|byte| byte.is_ascii_uppercase())
    {
        return Err(wrong());
    }
    let digits: Vec<u32> = isin
        .chars()
        .flat_map(|character| match character.to_digit(36).unwrap_or_default() {
            digit @ 0..=9 => vec![digit],
            letter => vec![letter / 10, letter % 10],
        })
        .collect();
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(index, digit)| if index % 2 == 1 { digit * 2 / 10 + digit * 2 % 10 } else { *digit })
        .sum();
    if sum.is_multiple_of(10) {
        Ok(isin)
    } else {
        Err(wrong())
    }
}

pub(super) fn save_holdings(connection: &mut SqliteConnection, security_id: i32, holdings: &[Holding]) -> Result<()> {
    diesel::delete(fund_holdings::table.filter(fund_holdings::security_id.eq(security_id)))
        .execute(connection)
        .map_err(text)?;
    for holding in holdings {
        diesel::insert_into(fund_holdings::table)
            .values((fund_holdings::security_id.eq(security_id), holding))
            .execute(connection)
            .map_err(text)?;
    }
    Ok(())
}

pub fn delete(connection: &mut SqliteConnection, input: &DeleteInput) -> Result<()> {
    connection.transaction::<_, Failure, _>(|connection| Ok(delete_row(connection, input)?)).map_err(|failure| failure.0)
}

/// Without a new version, the one before goes on for as long as the new one would have. Without its first version, the
/// whole item goes.
fn detach_versions(connection: &mut SqliteConnection, id: i32) -> Result<()> {
    let all = rows!(connection, budget_items, BudgetItem, budget_items::id)?;
    let Some(deleted) = all.iter().find(|row| row.id == id) else { return Ok(()) };
    if let Some(before) = version_before(&all, deleted)? {
        let longer = BudgetItem { valid_to: deleted.valid_to, ..before.data.clone() };
        save_row!(connection, budget_items, Some(before.id), &longer)?;
        return Ok(());
    }
    for version in versions_after(&all, deleted)? {
        diesel::delete(budget_items::table.find(version.id)).execute(connection).map_err(text)?;
    }
    Ok(())
}

/// Items and the account for bills refer to a pot by name.
fn rename_pot(connection: &mut SqliteConnection, old: &str, new: Option<&str>) -> Result<()> {
    for item in rows!(connection, budget_items, BudgetItem, budget_items::id)? {
        if item.pot.as_deref().is_some_and(|pot| same_name(pot, old)) {
            diesel::update(budget_items::table.find(item.id))
                .set(budget_items::pot.eq(new))
                .execute(connection)
                .map_err(text)?;
        }
    }
    let before = settings(connection)?.reserve_pots;
    if before.iter().any(|name| same_name(name, old)) {
        let renamed = |name: String| if same_name(&name, old) { new.map(str::to_string) } else { Some(name) };
        let after: Vec<String> = before.into_iter().filter_map(renamed).collect();
        set_settings(connection, Map::from_iter([("reserve_pots".to_string(), after.into())]))?;
    }
    Ok(())
}

fn delete_row(connection: &mut SqliteConnection, input: &DeleteInput) -> Result<()> {
    match input.kind {
        EntryKind::BudgetItem => detach_versions(connection, input.id)?,
        EntryKind::Pot => {
            if let Some(pot) = pots(connection)?.into_iter().find(|pot| pot.id == input.id) {
                rename_pot(connection, &pot.name, None)?;
            }
        }
        _ => {}
    }
    macro_rules! remove {
        ($table:ident) => {
            diesel::delete($table::table.find(input.id)).execute(connection)
        };
    }
    let removed = match input.kind {
        EntryKind::BudgetItem => remove!(budget_items),
        EntryKind::Pot => remove!(pots),
        EntryKind::Position => remove!(positions),
        EntryKind::Asset => remove!(assets),
        EntryKind::Goal => remove!(goals),
        EntryKind::TaxAllowance => remove!(tax_allowances),
        EntryKind::Balance => {
            let date = input.date.ok_or("the date of the balance is missing")?;
            let of_day = account_balances::bank_account_id.eq(input.id).and(account_balances::date.eq(date));
            diesel::delete(account_balances::table.filter(of_day)).execute(connection)
        }
    }
    .map_err(text)?;
    if removed == 0 {
        return Err(format!("there is no such entry {}", input.id));
    }
    Ok(())
}

/// Everything planning stores about an account. Foreign keys are not enforced, so this has to be done by hand.
pub fn forget_account(connection: &mut SqliteConnection, account_id: i32) -> QueryResult<()> {
    diesel::delete(account_details::table.find(account_id)).execute(connection)?;
    diesel::delete(account_balances::table.filter(account_balances::bank_account_id.eq(account_id)))
        .execute(connection)?;
    diesel::delete(positions::table.filter(positions::bank_account_id.eq(account_id))).execute(connection)?;
    diesel::update(pots::table.filter(pots::bank_account_id.eq(account_id)))
        .set(pots::bank_account_id.eq(None::<i32>))
        .execute(connection)?;
    let left = transactions::table.filter(transactions::bank_account_id.ne(account_id)).select(transactions::id);
    diesel::delete(transaction_details::table.filter(transaction_details::transaction_id.ne_all(left)))
        .execute(connection)?;
    Ok(())
}

/// Lets a transaction roll back with a message.
pub(super) struct Failure(pub String);

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Failure(message)
    }
}

impl From<&str> for Failure {
    fn from(message: &str) -> Self {
        Failure(message.to_string())
    }
}

impl From<diesel::result::Error> for Failure {
    fn from(error: diesel::result::Error) -> Self {
        Failure(error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{
        database::test_connection,
        planning::{
            budget,
            import::*,
            tools::run,
        },
    };

    fn demo() -> Value {
        serde_json::from_str(include_str!("../../../doc/examples/demo-plan.json")).unwrap()
    }

    fn imported() -> SqliteConnection {
        let mut connection = test_connection();
        run(&mut connection, "import_plan", json!({ "plan": demo() })).unwrap();
        connection
    }

    fn day(text: &str) -> Day {
        text.parse().unwrap()
    }

    fn object(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    #[test]
    fn the_demo_plan_survives_a_round_trip() {
        let mut connection = imported();
        let input = ExportPlanInput { with_holdings: true, ..Default::default() };
        let exported = export_plan(&mut connection, Day::today(), input).unwrap();
        let exported: PlanFile = serde_json::from_value(exported).unwrap();
        let original: PlanFile = serde_json::from_value(demo()).unwrap();
        assert_eq!(exported.budget_items, original.budget_items);
        assert_eq!(exported.accounts, original.accounts);
        assert_eq!(exported.pots, original.pots);
        assert_eq!(exported.positions, original.positions);
        assert_eq!(exported.goals, original.goals);
        assert_eq!(exported.settings, original.settings);
        assert_eq!(exported.tax_allowances, original.tax_allowances);
        assert_eq!(exported.evaluations, original.evaluations);
        let holdings = |file: &PlanFile| -> Vec<usize> {
            let all = file.securities.as_ref().unwrap();
            all.iter().map(|security| security.holdings.as_ref().map_or(0, Vec::len)).collect()
        };
        assert_eq!(holdings(&exported), holdings(&original));
    }

    #[test]
    fn importing_twice_changes_nothing() {
        let mut connection = imported();
        let before = load(&mut connection, day("2027-01-01")).unwrap();
        run(&mut connection, "import_plan", json!({ "plan": demo() })).unwrap();
        let after = load(&mut connection, day("2027-01-01")).unwrap();
        assert_eq!(before.items.len(), after.items.len());
        assert_eq!(before.accounts, after.accounts);
        assert_eq!(before.holdings, after.holdings);
    }

    #[test]
    fn a_dry_run_writes_nothing_and_a_broken_plan_neither() {
        let mut connection = test_connection();
        let summary = run(&mut connection, "import_plan", json!({ "plan": demo(), "dry_run": true })).unwrap();
        assert_eq!(summary["dry_run"], true);
        assert!(load(&mut connection, Day::today()).unwrap().items.is_empty());

        let mut broken = demo();
        broken["positions"][0]["security"] = json!("Nobody knows this");
        let error = run(&mut connection, "import_plan", json!({ "plan": broken })).unwrap_err();
        assert!(error.contains("Nobody knows this"), "{error}");
        assert!(load(&mut connection, Day::today()).unwrap().items.is_empty());
    }

    #[test]
    fn a_typo_in_a_field_is_reported() {
        let mut connection = test_connection();
        let item = json!({ "name": "Rent", "kind": "expense", "cost_type": "fixed", "ammount": 5 });
        let error = run(&mut connection, "set_budget_item", item).unwrap_err();
        assert!(error.contains("ammount"), "{error}");
    }

    #[test]
    fn changing_an_item_keeps_the_other_fields_and_null_clears_one() {
        let mut connection = test_connection();
        let new = json!({ "name": "Gym", "kind": "expense", "cost_type": "fixed", "amount": 30, "pot": "Fun" });
        let id = set_budget_item(&mut connection, None, None, object(new)).unwrap().id;
        set_budget_item(&mut connection, Some(id), None, object(json!({ "amount": 35.5, "pot": null }))).unwrap();
        let plan = load(&mut connection, Day::today()).unwrap();
        assert_eq!(plan.items.len(), 1);
        assert_eq!(plan.items[0].amount, Money(3550));
        assert_eq!(plan.items[0].pot, None);
        assert_eq!(plan.items[0].name, "Gym");
    }

    #[test]
    fn a_new_item_goes_to_the_end() {
        let mut connection = imported();
        let new = json!({ "name": "Piano lessons", "kind": "expense", "cost_type": "variable", "amount": 60 });
        let id = set_budget_item(&mut connection, None, None, object(new)).unwrap().id;
        assert_eq!(load(&mut connection, Day::today()).unwrap().items.last().unwrap().id, id);
    }

    #[test]
    fn a_change_from_a_date_on_keeps_the_past() {
        let mut connection = test_connection();
        let new = json!({ "name": "Rent", "kind": "expense", "cost_type": "fixed", "amount": 500 });
        let id = set_budget_item(&mut connection, None, None, object(new)).unwrap().id;
        let change = object(json!({ "amount": 550 }));
        set_budget_item(&mut connection, Some(id), Some(day("2027-03-01")), change.clone()).unwrap();
        let plan = load(&mut connection, Day::today()).unwrap();
        let versions: Vec<_> = plan.items.iter().map(|item| (item.amount, item.valid_from, item.valid_to)).collect();
        assert_eq!(
            versions,
            [(Money(50_000), None, Some(day("2027-02-28"))), (Money(55_000), Some(day("2027-03-01")), None)]
        );
        // within a month, both versions would count
        assert!(set_budget_item(&mut connection, Some(id), Some(day("2027-02-15")), change.clone()).is_err());
        // the old version has ended by now
        assert!(set_budget_item(&mut connection, Some(id), Some(day("2027-06-01")), change).is_err());
    }

    #[test]
    fn deleting_a_change_brings_the_old_price_back() {
        let mut connection = test_connection();
        let new = json!({ "name": "Rent", "kind": "expense", "cost_type": "fixed", "amount": 500, "valid_to": "2029-12-31" });
        let id = set_budget_item(&mut connection, None, None, object(new)).unwrap().id;
        let mut change = |id, from, amount| {
            set_budget_item(&mut connection, Some(id), Some(day(from)), object(json!({ "amount": amount }))).unwrap().id
        };
        let second = change(id, "2027-03-01", 550);
        let third = change(second, "2028-03-01", 600);
        let mut delete_item = |id| {
            delete(&mut connection, &DeleteInput { kind: EntryKind::BudgetItem, id, date: None }).unwrap();
            let plan = load(&mut connection, Day::today()).unwrap();
            plan.items.iter().map(|item| (item.id, item.valid_from, item.valid_to)).collect::<Vec<_>>()
        };
        let (until, end) = (Some(day("2028-02-29")), Some(day("2029-12-31")));
        assert_eq!(delete_item(second), [(id, None, until), (third, Some(day("2028-03-01")), end)]);
        assert_eq!(delete_item(third), [(id, None, end)]);
        assert_eq!(delete_item(id), []);
    }

    /// Amount, first and last day of every version in the order they were entered
    fn versions(connection: &mut SqliteConnection) -> Vec<(i64, Option<String>, Option<String>)> {
        let text = |day: Option<Day>| day.map(|day| day.to_string());
        let mut items = load(connection, Day::today()).unwrap().items;
        items.sort_by_key(|item| item.id);
        items.iter().map(|item| (item.amount.0 / 100, text(item.valid_from), text(item.valid_to))).collect()
    }

    fn version(amount: i64, from: &str, to: &str) -> (i64, Option<String>, Option<String>) {
        let day = |day: &str| (!day.is_empty()).then(|| day.to_string());
        (amount, day(from), day(to))
    }

    /// Rent of 500, 550 from March and 600 from July 2027; the ids of the three versions
    fn rent(connection: &mut SqliteConnection) -> [i32; 3] {
        let new = json!({ "name": "Rent", "kind": "expense", "cost_type": "fixed", "amount": 500 });
        let first = set_budget_item(connection, None, None, object(new)).unwrap().id;
        let mut change = |id, from, amount| {
            set_budget_item(connection, Some(id), Some(day(from)), object(json!({ "amount": amount }))).unwrap().id
        };
        let second = change(first, "2027-03-01", 550);
        [first, second, change(second, "2027-07-01", 600)]
    }

    #[test]
    fn versions_never_overlap_when_a_start_moves() {
        let mut connection = test_connection();
        let [_, second, third] = rent(&mut connection);
        let change = object(json!({ "amount": 560 }));
        set_budget_item(&mut connection, Some(second), Some(day("2027-02-01")), change).unwrap();
        // by hand, and later than before
        set_budget_item(&mut connection, Some(third), None, object(json!({ "valid_from": "2027-09-01" }))).unwrap();
        assert_eq!(
            versions(&mut connection),
            [
                version(500, "", "2027-01-31"),
                version(560, "2027-02-01", "2027-08-31"),
                version(600, "2027-09-01", "")
            ]
        );
        // in front of the version before, or without a start, both would count
        assert!(set_budget_item(&mut connection, Some(third), Some(day("2027-01-01")), Map::new()).is_err());
        let change = object(json!({ "valid_from": null }));
        assert!(set_budget_item(&mut connection, Some(second), None, change).is_err());
    }

    #[test]
    fn an_item_that_ends_has_no_later_versions() {
        let mut connection = test_connection();
        let [first, second, _] = rent(&mut connection);
        // written back with the end it has
        let same = object(json!({ "amount": 550, "valid_to": "2027-06-30" }));
        set_budget_item(&mut connection, Some(second), None, same).unwrap();
        assert_eq!(versions(&mut connection).len(), 3);
        // ended on the day before the next version
        set_budget_item(&mut connection, Some(second), None, object(json!({ "valid_to": "2027-06-30" }))).unwrap();
        assert_eq!(versions(&mut connection).len(), 2);
        set_budget_item(&mut connection, Some(first), None, object(json!({ "valid_to": "2027-01-31" }))).unwrap();
        assert_eq!(versions(&mut connection), [version(500, "", "2027-01-31")]);
    }

    #[test]
    fn name_and_place_belong_to_all_versions() {
        let mut connection = test_connection();
        let [_, second, _] = rent(&mut connection);
        let change = object(json!({ "name": "Flat", "sort_order": 7, "note": "only here" }));
        set_budget_item(&mut connection, Some(second), None, change).unwrap();
        let items = load(&mut connection, Day::today()).unwrap().items;
        assert!(items.iter().all(|item| item.name == "Flat" && item.sort_order == 7));
        assert_eq!(items.iter().filter(|item| item.note.is_some()).count(), 1);
    }

    #[test]
    fn an_expense_can_become_an_income() {
        let mut connection = test_connection();
        let [_, _, last] = rent(&mut connection);
        let change = object(json!({ "kind": "income", "cost_type": null, "amount": 50 }));
        let changed = set_budget_item(&mut connection, Some(last), Some(day("2028-01-01")), change).unwrap().id;
        assert_eq!(versions(&mut connection).last(), Some(&version(50, "2028-01-01", "")));
        delete(&mut connection, &DeleteInput { kind: EntryKind::BudgetItem, id: changed, date: None }).unwrap();
        assert_eq!(versions(&mut connection).last(), Some(&version(600, "2027-07-01", "")));
    }

    #[test]
    fn deleting_the_first_version_deletes_the_item() {
        let mut connection = test_connection();
        let [first, ..] = rent(&mut connection);
        delete(&mut connection, &DeleteInput { kind: EntryKind::BudgetItem, id: first, date: None }).unwrap();
        assert_eq!(versions(&mut connection), []);
    }

    #[test]
    fn items_with_the_same_name_keep_their_own_versions() {
        let mut connection = test_connection();
        let mut add = |amount| {
            let new = json!({ "name": "Insurance", "kind": "expense", "cost_type": "security", "amount": amount });
            let id = set_budget_item(&mut connection, None, None, object(new)).unwrap().id;
            let change = object(json!({ "amount": amount + 1 }));
            set_budget_item(&mut connection, Some(id), Some(day("2027-03-01")), change).unwrap().id
        };
        let (_, changed) = (add(10), add(20));
        delete(&mut connection, &DeleteInput { kind: EntryKind::BudgetItem, id: changed, date: None }).unwrap();
        assert_eq!(
            versions(&mut connection),
            [version(10, "", "2027-02-28"), version(11, "2027-03-01", ""), version(20, "", "")]
        );
    }

    #[test]
    fn the_account_for_bills_follows_new_names() {
        let mut connection = imported();
        let target = |connection: &mut SqliteConnection| {
            let result = run(connection, "reserve_target", json!({ "date": "2027-01-01" })).unwrap();
            (result["target"].clone(), result["items"].as_array().unwrap().len())
        };
        let before = target(&mut connection);
        assert!(before.0.is_number());
        let pot = load(&mut connection, Day::today()).unwrap().pot("Yearly bills").unwrap().id;
        set_pot(&mut connection, Some(pot), object(json!({ "name": "Annual bills" }))).unwrap();
        let account = known_account(&mut connection, "Bills account").unwrap();
        set_account(&mut connection, Some(account), object(json!({ "name": "Bills" }))).unwrap();
        assert_eq!(target(&mut connection), before);
        // one name, one entry
        assert!(set_pot(&mut connection, Some(pot), object(json!({ "name": "cat" }))).is_err());
        assert!(set_account(&mut connection, Some(account), object(json!({ "name": "depot" }))).is_err());

        delete(&mut connection, &DeleteInput { kind: EntryKind::Pot, id: pot, date: None }).unwrap();
        let plan = load(&mut connection, Day::today()).unwrap();
        assert_eq!(plan.settings.reserve_pots, Vec::<String>::new());
        assert!(plan.items.iter().all(|item| item.pot.as_deref().is_none_or(|pot| plan.pot(pot).is_some())));
    }

    #[test]
    fn a_pot_that_an_item_names_exists() {
        let mut connection = imported();
        let mut pot_of = |name: &str| {
            let new = json!({ "name": "X", "kind": "expense", "cost_type": "fixed", "amount": 1, "pot": name });
            let id = set_budget_item(&mut connection, None, None, object(new)).unwrap().id;
            let plan = load(&mut connection, Day::today()).unwrap();
            let pot = plan.items.iter().find(|item| item.id == id).unwrap().pot.clone().unwrap();
            assert!(plan.pots.iter().any(|known| known.name == pot));
            pot
        };
        assert_eq!(pot_of(" cat"), "Cat");
        assert_eq!(pot_of("Garden "), "Garden");
    }

    #[test]
    fn what_hidden_accounts_hold_is_exported_too() {
        let mut connection = imported();
        let position = json!({ "account": "Old savings account", "name": "Silver", "kind": "commodity", "value": 777 });
        run(&mut connection, "set_position", position).unwrap();
        let plan = run(&mut connection, "export_plan", json!({ "with_holdings": true })).unwrap();
        run(&mut connection, "import_plan", json!({ "plan": plan })).unwrap();
        assert_eq!(run(&mut connection, "export_plan", json!({ "with_holdings": true })).unwrap(), plan);
        assert!(positions(&mut connection).unwrap().iter().any(|position| position.value == Money(77_700)));
    }

    #[test]
    fn a_position_is_imported_once() {
        let mut connection = imported();
        let position = |security: &str| json!({ "account": "Depot", "security": security, "value": 1, "as_of": "2027-01-01" });
        let mut import = |positions: Value| {
            let securities = json!([
                { "name": "Twin", "kind": "stock" }, { "name": "Twin", "kind": "stock", "isin": "US0378331005" }
            ]);
            let plan = json!({ "format": "youfinance-plan", "version": 1, "securities": securities, "positions": positions });
            run(&mut connection, "import_plan", json!({ "plan": plan })).map(|_| ())
        };
        assert!(import(json!([position("Twin"), position("twin")])).unwrap_err().contains("listed twice"));
        import(json!([position("Twin"), position("US0378331005")])).unwrap();
    }

    #[test]
    fn a_new_value_keeps_the_quantity() {
        let mut connection = imported();
        let silver = |rest: Value| {
            let mut position = object(json!({ "account": "Depot", "name": "Silver", "kind": "commodity" }));
            position.extend(object(rest));
            Value::Object(position)
        };
        run(&mut connection, "set_position", silver(json!({ "value": 100, "quantity": 12.5 }))).unwrap();
        run(&mut connection, "set_position", silver(json!({ "value": 110 }))).unwrap();
        assert_eq!(positions(&mut connection).unwrap().last().unwrap().quantity, Some(12.5));
    }

    #[test]
    fn a_loan_is_entered_as_what_is_owed() {
        let mut connection = test_connection();
        let loan = |amount: i32| {
            json!({ "name": "Loan", "kind": "loan", "balances": [{ "date": "2027-01-01", "amount": amount }] })
        };
        assert!(run(&mut connection, "set_account", loan(5000)).is_err());
        run(&mut connection, "set_account", loan(-5000)).unwrap();
        assert!(run(&mut connection, "set_balance", json!({ "account": "Loan", "amount": 4900 })).is_err());
        run(&mut connection, "set_balance", json!({ "account": "Loan", "amount": 0 })).unwrap();
    }

    #[test]
    fn a_wrong_date_is_refused_and_a_wrong_balance_deleted() {
        let mut connection = imported();
        for date in ["+12345-1-1", "-2027-1-01", "2027- 1-01", "2027-1-001", "2027-13-01"] {
            let balance = json!({ "account": "Depot", "amount": 1, "date": date });
            assert!(run(&mut connection, "set_balance", balance).is_err(), "{date}");
        }
        let before = accounts(&mut connection).unwrap();
        let balance = json!({ "account": "Depot", "amount": 1, "date": "2072-01-01" });
        let id = run(&mut connection, "set_balance", balance).unwrap()["id"].clone();
        let mut delete = |date: Value| {
            run(&mut connection, "delete_entry", json!({ "kind": "balance", "id": id, "date": date }))
        };
        assert!(delete(Value::Null).is_err());
        delete(json!("2072-01-01")).unwrap();
        assert!(delete(json!("2072-01-01")).is_err());
        let balances = |accounts: Vec<Row<Account>>| -> Vec<_> { accounts.into_iter().map(|row| row.data.balances).collect() };
        assert_eq!(balances(accounts(&mut connection).unwrap()), balances(before));
    }

    #[test]
    fn the_last_booking_of_a_day_is_found_in_either_order() {
        let (oldest_first, newest_first) = ([(-20, 80), (50, 130)], [(50, 130), (-20, 80)]);
        assert_eq!(closing_balance(&oldest_first, None), 130);
        assert_eq!(closing_balance(&newest_first, None), 130);
        // back at the balance of the day before
        assert_eq!(closing_balance(&[(10, 100), (-10, 90)], Some(Money(100))), 100);
        // gaps in the statement: the last one that is listed
        assert_eq!(closing_balance(&[(1, 50), (1, 70)], None), 70);
    }

    #[test]
    fn bookings_fill_the_days_around_the_known_balances() {
        let day = |text: &str| text.parse::<Day>().unwrap();
        let known = |balances: &[(&str, i64)]| -> Vec<Balance> {
            let balance = |(date, amount): &(&str, i64)| Balance {
                date: day(date),
                amount: Money(*amount),
                source: "manual".to_string(),
            };
            balances.iter().map(balance).collect()
        };
        let days: BTreeMap<Day, Money> =
            [("2026-01-05", 100), ("2026-01-20", -30), ("2026-02-10", 5), ("2026-02-20", 7), ("2026-03-05", 1)]
                .map(|(date, amount)| (day(date), Money(amount)))
                .into();
        let filled = |balances: &[(&str, i64)]| -> Vec<(String, i64, bool)> {
            let found = with_days_between(known(balances), &days).into_iter();
            found.map(|found| (found.date.to_string(), found.amount.0, found.source == "manual")).collect()
        };
        let expected = |balances: &[(&str, i64, bool)]| -> Vec<(String, i64, bool)> {
            balances.iter().map(|(date, amount, manual)| (date.to_string(), *amount, *manual)).collect()
        };

        // what is entered wins, also where it does not fit: 76 instead of 75. Nothing is added after the last one
        assert_eq!(
            filled(&[("2026-01-20", 70), ("2026-02-10", 76), ("2026-02-28", 80)]),
            expected(&[
                ("2026-01-04", 0, false),
                ("2026-01-05", 100, false),
                ("2026-01-19", 100, false),
                ("2026-01-20", 70, true),
                ("2026-02-10", 76, true),
                ("2026-02-20", 83, false),
                ("2026-02-28", 80, true),
            ])
        );
        // the first balance is older than all bookings
        assert_eq!(
            filled(&[("2026-01-01", 9), ("2026-01-20", 79)]),
            expected(&[("2026-01-01", 9, true), ("2026-01-05", 109, false), ("2026-01-20", 79, true)])
        );
        // without a balance, nothing is known
        assert!(filled(&[]).is_empty());
    }

    #[test]
    fn only_money_in_euros_is_counted_back() {
        let mut connection = test_connection();
        for (name, kind, currency) in [("Main", "checking", "EUR"), ("Depot", "depot", "EUR"), ("Abroad", "savings", "USD")] {
            run(&mut connection, "set_account", json!({ "name": name, "kind": kind })).unwrap();
            run(&mut connection, "set_balance", json!({ "account": name, "amount": 10, "date": "2026-12-01" })).unwrap();
            let booking = json!({ "date": "2026-11-01", "amount": 10, "currency": currency, "counterparty": "Someone" });
            run(&mut connection, "import_transactions", json!({ "account": name, "transactions": [booking] })).unwrap();
        }
        let plan = load(&mut connection, "2026-12-31".parse().unwrap()).unwrap();
        let found: Vec<_> = plan.accounts.iter().map(|account| account.balances.len()).collect();
        assert_eq!(found, [3, 1, 1]);

        // the export has only what was entered
        let exported = run(&mut connection, "export_plan", json!({})).unwrap();
        assert!(exported["accounts"].as_array().unwrap().iter().all(|account| account["balances"].as_array().unwrap().len() == 1));
    }

    #[test]
    fn balances_in_other_currencies_do_not_count_as_euros() {
        let mut connection = test_connection();
        let id = run(&mut connection, "set_account", json!({ "name": "Travel" })).unwrap()["id"].as_i64().unwrap();
        for (currency, balance) in [("EUR", 1_000), ("USD", 900_000)] {
            diesel::sql_query(format!(
                "INSERT INTO transactions (amount_minor, currency_code, booking_date, balance_after_minor, bank_account_id)
                 VALUES (-100, '{currency}', '2026-12-0{}', {balance}, {id})",
                currency.len() + usize::from(currency == "USD")
            ))
            .execute(&mut connection)
            .unwrap();
        }
        let accounts = accounts(&mut connection).unwrap();
        let amounts: Vec<Money> = accounts[0].balances.iter().map(|balance| balance.amount).collect();
        assert_eq!(amounts, [Money(1_000)]);
    }

    #[test]
    fn a_setting_can_be_reset() {
        let mut connection = test_connection();
        let changed = set_settings(&mut connection, object(json!({ "withdrawal_rate": 0.03 }))).unwrap();
        assert_eq!(changed.withdrawal_rate, 0.03);
        let reset = set_settings(&mut connection, object(json!({ "withdrawal_rate": null }))).unwrap();
        assert_eq!(reset, Settings::default());
        assert!(set_settings(&mut connection, object(json!({ "withdrawal_rate": 4 }))).is_err());
    }

    #[test]
    fn renaming_a_pot_takes_its_items_along() {
        let mut connection = imported();
        let plan = load(&mut connection, Day::today()).unwrap();
        let (cat, items) = (plan.pot("Cat").unwrap().id, 2);
        set_pot(&mut connection, Some(cat), object(json!({ "name": "Pets" }))).unwrap();
        let plan = load(&mut connection, Day::today()).unwrap();
        assert_eq!(plan.items.iter().filter(|item| item.pot.as_deref() == Some("Pets")).count(), items);
        assert_eq!(plan.pot("pets").unwrap().cap, Some(Money(80_000)));
    }

    #[test]
    fn hidden_accounts_are_left_out_but_can_be_shown_again() {
        let mut connection = imported();
        let name = "Old savings account";
        assert!(load(&mut connection, Day::today()).unwrap().account_named(name).is_none());
        set_account(&mut connection, None, object(json!({ "name": name, "hidden": false }))).unwrap();
        assert!(load(&mut connection, Day::today()).unwrap().account_named(name).is_some());
    }

    #[test]
    fn a_position_creates_its_security_once() {
        let mut connection = imported();
        let before = load(&mut connection, Day::today()).unwrap();
        let position = json!({ "account": "Depot", "isin": "US67066G1040", "name": "NVIDIA", "kind": "stock", "value": 100 });
        run(&mut connection, "set_position", position).unwrap();
        run(&mut connection, "set_position", json!({ "account": "Depot", "isin": "US67066G1040", "value": 120 })).unwrap();
        let after = load(&mut connection, Day::today()).unwrap();
        assert_eq!(after.securities.len(), before.securities.len() + 1);
        assert_eq!(after.positions.len(), before.positions.len() + 1);
        assert_eq!(after.positions.last().unwrap().value, Money(12_000));
        let wrong = json!({ "account": "Depot", "isin": "US67066G1041", "name": "X", "kind": "stock", "value": 1 });
        assert!(run(&mut connection, "set_position", wrong).is_err());
    }

    #[test]
    fn a_deleted_account_leaves_nothing_behind() {
        let mut connection = imported();
        let depot = known_account(&mut connection, "Depot").unwrap();
        forget_account(&mut connection, depot).unwrap();
        let plan = load(&mut connection, Day::today()).unwrap();
        assert!(plan.positions.iter().all(|position| position.account_id != depot));
        assert!(plan.pots.iter().all(|pot| pot.account.as_deref() != Some("Depot")));
        assert!(plan.account(depot).unwrap().balances.is_empty());
    }

    // --- what comes from transactions ---

    /// The demo plan without due dates and with transactions for two of its items: a monthly and a yearly one.
    fn with_transactions() -> SqliteConnection {
        let mut plan = demo();
        for item in plan["budget_items"].as_array_mut().unwrap() {
            item.as_object_mut().unwrap().remove("due_date");
        }
        let mut connection = test_connection();
        run(&mut connection, "import_plan", json!({ "plan": plan })).unwrap();
        let mut rows: Vec<Value> = (1..=12)
            .map(|month| json!({ "date": format!("2026-{month:02}-07"), "amount": -14.99, "counterparty": "Mobile phone Ltd" }))
            .collect();
        rows.push(json!({ "date": "2026-06-11", "amount": -99.99, "counterparty": "Cloud storage Inc" }));
        rows.push(json!({ "date": "2026-12-20", "amount": -3.2, "counterparty": "Bakery" }));
        let input = json!({ "account": "Main account", "transactions": rows });
        run(&mut connection, "import_transactions", input).unwrap();
        connection
    }

    fn item_called(plan: &Plan, name: &str) -> Row<BudgetItem> {
        plan.items.iter().find(|item| item.name == name).unwrap().clone()
    }

    #[test]
    fn what_comes_from_transactions_is_never_stored_or_exported() {
        let mut connection = with_transactions();
        let today = day("2026-12-21");
        let export = |connection: &mut SqliteConnection| export_plan(connection, today, Default::default()).unwrap();
        let before = export(&mut connection);

        // it is used ...
        let plan = load(&mut connection, today).unwrap();
        let (phone, cloud) = (item_called(&plan, "Mobile phone"), item_called(&plan, "Cloud storage"));
        let budget = serde_json::to_value(budget::budget(&plan, today.month())).unwrap().to_string();
        assert!(budget.contains("Mobile phone Ltd") && budget.contains("2027-01-07"), "{budget}");
        let costs = budget::yearly_costs(&plan, today.month());
        let cloud_bill = costs.bills.iter().find(|bill| bill.id == cloud.id).unwrap();
        assert_eq!((cloud_bill.next_due, cloud_bill.due_from_transactions), (Some(day("2027-06-11")), true));
        assert!(!costs.due_date_unknown.contains(&cloud.name));

        // ... but it is not in the items, not even after they were changed
        assert_eq!((phone.due_date, cloud.due_date), (None, None));
        run(&mut connection, "set_budget_item", json!({ "id": phone.id, "amount": 15.99 })).unwrap();
        run(&mut connection, "set_budget_item", json!({ "id": phone.id, "amount": 16.99, "change_from": "2027-01-01" })).unwrap();
        let changed = load(&mut connection, today).unwrap();
        let versions: Vec<_> = changed.items.iter().filter(|item| item.name == "Mobile phone").collect();
        assert_eq!(versions.iter().map(|item| (item.due_date, item.payee.clone())).collect::<Vec<_>>(), vec![(None, None); 2]);
        assert_eq!(budget::budget(&changed, today.month()).totals.expenses, {
            let without = Plan { bookings: Vec::new(), found: Default::default(), ..changed.clone() };
            budget::budget(&without, today.month()).totals.expenses
        });

        // and a round trip changes nothing
        let mut connection = with_transactions();
        run(&mut connection, "import_plan", json!({ "plan": before })).unwrap();
        assert_eq!(export(&mut connection), before);
        let mut empty = test_connection();
        run(&mut empty, "import_plan", json!({ "plan": before })).unwrap();
        assert_eq!(export(&mut empty), before);
    }

    #[test]
    fn all_versions_have_the_same_payee() {
        let mut connection = with_transactions();
        let phone = item_called(&load(&mut connection, Day::today()).unwrap(), "Mobile phone");
        let change = json!({ "id": phone.id, "amount": 20, "change_from": "2027-02-01" });
        let id = run(&mut connection, "set_budget_item", change).unwrap()["id"].clone();
        let payees = |connection: &mut SqliteConnection| {
            let plan = load(connection, Day::today()).unwrap();
            let versions = plan.items.iter().filter(|item| item.name == "Mobile phone");
            versions.map(|item| item.payee.clone()).collect::<Vec<_>>()
        };
        run(&mut connection, "set_budget_item", json!({ "id": id, "payee": "Mobile phone Ltd; Telecom" })).unwrap();
        assert_eq!(payees(&mut connection), vec![Some("Mobile phone Ltd; Telecom".to_string()); 2]);
        assert!(run(&mut connection, "set_budget_item", json!({ "id": id, "payee": " - " })).is_err());
        run(&mut connection, "set_budget_item", json!({ "id": phone.id, "payee": null })).unwrap();
        assert_eq!(payees(&mut connection), [None, None]);
    }

    #[test]
    fn an_account_has_its_own_iban() {
        let mut connection = imported();
        let iban = |connection: &mut SqliteConnection, name: &str| {
            load(connection, Day::today()).unwrap().account_named(name).unwrap().iban.clone()
        };
        let mut set = |input: Value| run(&mut connection, "set_account", input);
        set(json!({ "name": "Main account", "iban": "de09 0000 0000 0000 0000 01" })).unwrap();
        // a typing error, and the IBAN of another account
        assert!(set(json!({ "name": "Main account", "iban": "DE10 0000 0000 0000 0000 01" })).is_err());
        let taken = set(json!({ "name": "Bills account", "iban": "DE09000000000000000001" })).unwrap_err();
        assert!(taken.contains("Main account"), "{taken}");
        set(json!({ "name": "Main account", "note": "x" })).unwrap();
        // a plan without IBANs does not remove it
        run(&mut connection, "import_plan", json!({ "plan": demo() })).unwrap();
        assert_eq!(iban(&mut connection, "Main account").as_deref(), Some("DE09000000000000000001"));
        let mut exported = |with_ibans: bool| {
            run(&mut connection, "export_plan", json!({ "with_ibans": with_ibans })).unwrap().to_string()
        };
        assert!(!exported(false).contains("DE0900000") && exported(true).contains("DE0900000"));
        run(&mut connection, "set_account", json!({ "name": "Main account", "iban": null })).unwrap();
        assert_eq!(iban(&mut connection, "Main account"), None);
    }

    #[test]
    fn details_of_transactions_go_with_their_account() {
        let mut connection = imported();
        for name in ["Main account", "Bills account"] {
            let rows = json!([{ "date": "2026-12-01", "amount": -5, "own_transfer": true }]);
            run(&mut connection, "import_transactions", json!({ "account": name, "transactions": rows })).unwrap();
        }
        let main = known_account(&mut connection, "Main account").unwrap();
        // the way the app deletes an account
        diesel::delete(transactions::table.filter(transactions::bank_account_id.eq(main))).execute(&mut connection).unwrap();
        forget_account(&mut connection, main).unwrap();
        let left: i64 = transaction_details::table.count().get_result(&mut connection).unwrap();
        assert_eq!(left, 1);
    }
}
