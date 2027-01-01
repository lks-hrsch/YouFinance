//! Bank transactions as bookings of their account: signed, with the other side as the counterparty.

use std::collections::{
    BTreeMap,
    HashMap,
    HashSet,
};

use diesel::{
    prelude::*,
    sqlite::SqliteConnection,
};

use super::{
    inputs::*,
    model::*,
    names::*,
    plan::*,
    store::{
        text,
        Result,
    },
    types::*,
    views::*,
};
use crate::schema::*;

/// Days that can lie between the two bookings of a transfer from one bank to another.
const TRANSFER_DAYS: i64 = 3;
const DEFAULT_LIMIT: i32 = 50;
const MAX_LIMIT: i32 = 1000;
/// Of months the newest ones, otherwise the largest. The others are only counted
const MAX_GROUPS: usize = 100;

/// A transaction as its account sees it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Booking {
    pub id: i32,
    pub account_id: i32,
    pub day: Day,
    /// Negative: money left the account. In the currency of the booking
    pub amount: Money,
    pub currency: String,
    pub counterparty: Option<String>,
    pub iban: Option<String>,
    /// Booking text and remittance information
    pub text: String,
    /// Number of the contract for direct debits
    pub mandate: Option<String>,
    /// Between two of my own accounts
    pub own_transfer: bool,
    /// The other one of my accounts, if it is known
    pub other_account: Option<i32>,
}

impl Booking {
    pub fn in_euros(&self) -> bool {
        self.currency == "EUR"
    }

    /// Counterparty, text and mandate, to look for whole words.
    pub fn searchable(&self) -> String {
        let [counterparty, mandate] =
            [&self.counterparty, &self.mandate].map(|text| text.as_deref().unwrap_or_default());
        searchable(&format!("{counterparty} {} {mandate}", self.text))
    }
}

// --- reading -----------------------------------------------------------------------------------------------------------

#[derive(Queryable, Selectable)]
#[diesel(table_name = transactions, check_for_backend(diesel::sqlite::Sqlite))]
struct Transaction {
    id: i32,
    bank_account_id: i32,
    booking_date: String,
    amount_minor: i32,
    currency_code: String,
    debtor_name: Option<String>,
    debtor_iban: Option<String>,
    creditor_name: Option<String>,
    creditor_iban: Option<String>,
    booking_text: String,
    remittance_information: Option<String>,
    mandate_reference: Option<String>,
    value_date: Option<String>,
    balance_after_minor: Option<i32>,
    deleted_at: Option<String>,
}

/// Name and account number of one side of a transaction.
pub(super) type Side = (Option<String>, Option<String>);

impl Transaction {
    /// As its account sees it. Foreign date formats are skipped rather than guessed.
    fn booking(&self, (counterparty, number): Side) -> Option<Booking> {
        Some(Booking {
            id: self.id,
            account_id: self.bank_account_id,
            day: self.booking_date.get(..10)?.parse().ok()?,
            amount: Money(self.amount_minor.into()),
            currency: self.currency_code.trim().to_uppercase(),
            counterparty,
            iban: number.as_deref().and_then(iban),
            text: joined(&self.booking_text, self.remittance_information.as_deref()),
            mandate: self.mandate_reference.clone().filter(|mandate| !mandate.trim().is_empty()),
            own_transfer: false,
            other_account: None,
        })
    }
}

/// Booking text and remittance information as one text.
pub(super) fn joined(title: &str, purpose: Option<&str>) -> String {
    let texts = [Some(title), purpose].into_iter().flatten().filter(|text| !text.trim().is_empty());
    texts.collect::<Vec<_>>().join(" ")
}

/// Also the deleted ones, oldest first.
fn stored_transactions(connection: &mut SqliteConnection) -> Result<Vec<Transaction>> {
    transactions::table
        .select(Transaction::as_select())
        .order((transactions::booking_date, transactions::id))
        .load(connection)
        .map_err(text)
}

/// Bookings of these accounts, oldest first.
pub(super) fn load(connection: &mut SqliteConnection, accounts: &[Row<Account>]) -> Result<Vec<Booking>> {
    let mut found = stored_transactions(connection)?;
    found.retain(|found| found.deleted_at.is_none());
    let said: HashMap<i32, bool> = transaction_details::table
        .select((transaction_details::transaction_id, transaction_details::own_transfer))
        .load::<(i32, bool)>(connection)
        .map_err(text)?
        .into_iter()
        .collect();

    let own_sides = own_sides(accounts, &found);
    let mut bookings: Vec<Booking> = found
        .iter()
        .filter_map(|found| found.booking(counterparty(found, own_sides.get(&found.bank_account_id)?)))
        .collect();

    let own: Vec<(i32, Option<String>)> = accounts
        .iter()
        .filter(|account| !account.shared)
        .map(|account| (account.id, own_sides.get(&account.id).and_then(|side| iban(side.1.as_deref()?))))
        .collect();
    mark_own_transfers(&mut bookings, &own, &said);
    Ok(bookings)
}

/// Everything stored, to recognise it in an import.
pub(super) struct Stored {
    transactions: Vec<Transaction>,
    deleted: Vec<Transaction>,
    own_sides: HashMap<i32, Side>,
}

/// A stored transaction of one account.
pub(super) struct StoredBooking {
    /// Two if it is not certain which side is the account itself; then one of them has the wrong counterparty
    pub readings: Vec<Booking>,
    pub value_date: Option<String>,
    pub balance_after: Option<i32>,
    pub deleted: bool,
}

impl Stored {
    pub fn load(connection: &mut SqliteConnection, accounts: &[Row<Account>]) -> Result<Self> {
        let (transactions, deleted): (Vec<_>, Vec<_>) =
            stored_transactions(connection)?.into_iter().partition(|found| found.deleted_at.is_none());
        let own_sides = own_sides(accounts, &transactions);
        Ok(Stored { transactions, deleted, own_sides })
    }

    /// Name and number of an account, as far as they are entered or its transactions show them.
    pub fn own_side(&self, account_id: i32) -> Side {
        self.own_sides.get(&account_id).cloned().unwrap_or_default()
    }

    pub fn of_account(&self, account_id: i32, own: &Side) -> Vec<StoredBooking> {
        let all = self.transactions.iter().chain(&self.deleted).filter(|found| found.bank_account_id == account_id);
        all.map(|found| {
            let sides = match is_creditor_the_other(found, own) {
                Some(_) => vec![counterparty(found, own)],
                None => vec![debtor(found), creditor(found)],
            };
            StoredBooking {
                readings: sides.into_iter().filter_map(|side| found.booking(side)).collect(),
                value_date: found.value_date.clone(),
                balance_after: found.balance_after_minor,
                deleted: found.deleted_at.is_some(),
            }
        })
        .filter(|found| !found.readings.is_empty())
        .collect()
    }
}

/// Account numbers are compared without spaces. MT940 files have "bank code/account number" instead of an IBAN.
pub(super) fn account_number(text: &str) -> String {
    text.split_whitespace().collect::<String>().to_uppercase()
}

fn filled(text: &Option<String>) -> Option<String> {
    text.as_deref().map(str::trim).filter(|text| !text.is_empty()).map(str::to_string)
}

/// Name and number of each account in its transactions. An account that says its IBAN has that one.
fn own_sides(accounts: &[Row<Account>], transactions: &[Transaction]) -> HashMap<i32, Side> {
    let mut of_account: HashMap<i32, Vec<&Transaction>> = HashMap::new();
    for transaction in transactions {
        of_account.entry(transaction.bank_account_id).or_default().push(transaction);
    }
    let of = |account: &Row<Account>| of_account.get(&account.id).map(Vec::as_slice).unwrap_or_default();
    let mut sides: HashMap<i32, Side> = HashMap::new();
    for account in accounts {
        let (name, number) = who_pays(of(account));
        sides.insert(account.id, (name, account.iban.as_deref().map(account_number).or(number)));
    }
    let known: HashSet<String> = sides.values().filter_map(|side| side.1.clone()).collect();
    for account in accounts.iter().filter(|account| of(account).iter().all(|found| found.amount_minor >= 0)) {
        if let Some(side) = sides.get_mut(&account.id).filter(|side| side.1.is_none()) {
            *side = who_is_paid(of(account), &known);
        }
    }
    sides
}

/// The entry of a set that has no other.
fn only<T>(found: HashSet<T>) -> Option<T> {
    if found.len() == 1 {
        found.into_iter().next()
    } else {
        None
    }
}

/// Whoever pays is the debtor, so it is the owner if money leaves the account. Only counts if all bookings agree.
fn who_pays(transactions: &[&Transaction]) -> Side {
    let (mut names, mut numbers) = (HashSet::new(), HashSet::new());
    for booking in transactions.iter().filter(|booking| booking.amount_minor < 0) {
        names.extend(filled(&booking.debtor_name));
        numbers.extend(filled(&booking.debtor_iban).map(|number| account_number(&number)));
    }
    (only(names), only(numbers))
}

/// An account that only receives money, such as a pot, is the side that stays the same, or the one that is none of the
/// other accounts.
fn who_is_paid(transactions: &[&Transaction], others: &HashSet<String>) -> Side {
    let numbers = |side: fn(&Transaction) -> &Option<String>| {
        transactions.iter().filter_map(|found| filled(side(found))).map(|number| account_number(&number)).collect()
    };
    let (debtors, creditors): (HashSet<String>, HashSet<String>) =
        (numbers(|found| &found.debtor_iban), numbers(|found| &found.creditor_iban));
    let is_other = |found: &HashSet<String>| found.iter().any(|number| others.contains(number));
    let number = match (debtors.len(), creditors.len()) {
        (1, 2..) => only(debtors),
        (2.., 1) => only(creditors),
        (1, 1) if is_other(&creditors) => only(debtors),
        (1, 1) if is_other(&debtors) => only(creditors),
        _ => None,
    };
    (None, number)
}

fn debtor(found: &Transaction) -> Side {
    (filled(&found.debtor_name), filled(&found.debtor_iban))
}

fn creditor(found: &Transaction) -> Side {
    (filled(&found.creditor_name), filled(&found.creditor_iban))
}

/// The side that is not the account itself.
fn counterparty(booking: &Transaction, own: &Side) -> Side {
    // money that comes in without a sign of who is who is more likely from a bank connection
    if is_creditor_the_other(booking, own).unwrap_or(false) {
        creditor(booking)
    } else {
        debtor(booking)
    }
}

/// Bank files name the account itself always as the debtor, GoCardless the one who pays. `None` if nothing shows which of
/// them it is.
fn is_creditor_the_other(booking: &Transaction, own: &Side) -> Option<bool> {
    let (debtor, creditor) = (debtor(booking), creditor(booking));
    let is_own = |side: &Side| {
        let number = side.1.as_deref().map(account_number);
        match (&number, &own.1) {
            (Some(number), Some(own)) => Some(number == own),
            _ => None,
        }
    };
    let empty = |side: &Side| *side == (None, None);
    let incoming = booking.amount_minor >= 0;
    match (is_own(&debtor), is_own(&creditor)) {
        (Some(true), Some(true)) => Some(!incoming),
        (Some(true), _) => Some(true),
        (_, Some(true)) => Some(false),
        _ if empty(&debtor) || empty(&creditor) => Some(!empty(&creditor)),
        // "bank code/account number" only comes from a file
        _ if debtor.0.is_none() && debtor.1.as_deref().is_some_and(|number| iban(number).is_none()) => Some(true),
        // without account numbers, the name can still say whose side it is
        _ if incoming && own.0.is_some() && debtor.0 == own.0 => Some(true),
        _ if !incoming => Some(true),
        _ => None,
    }
}

// --- transfers between own accounts ------------------------------------------------------------------------------------

/// What the user said counts first, then the IBAN of the counterparty, then a booking of the same amount in the other
/// direction on another account. `own` are my accounts with their IBANs, joint accounts are not among them.
fn mark_own_transfers(bookings: &mut [Booking], own: &[(i32, Option<String>)], said: &HashMap<i32, bool>) {
    let ibans: HashMap<i32, &String> = own.iter().filter_map(|(id, iban)| Some((*id, iban.as_ref()?))).collect();
    let mine: HashSet<i32> = own.iter().map(|(id, _)| *id).collect();
    // the account another booking has to be on, if the IBAN says so
    let by_iban = |booking: &Booking| {
        let iban = booking.iban.as_ref()?;
        ibans.iter().find(|(id, own)| **own == iban && **id != booking.account_id).map(|(id, _)| *id)
    };
    for booking in bookings.iter_mut() {
        match said.get(&booking.id) {
            Some(said) => booking.own_transfer = *said,
            None if mine.contains(&booking.account_id) => {
                booking.other_account = by_iban(booking);
                booking.own_transfer = booking.other_account.is_some();
            }
            None => {}
        }
    }

    type Opposites = (Vec<usize>, Vec<usize>);
    let mut amounts: BTreeMap<(i64, &str), Opposites> = BTreeMap::new();
    for (index, booking) in bookings.iter().enumerate() {
        let possible = mine.contains(&booking.account_id) && said.get(&booking.id) != Some(&false);
        if possible && booking.amount != Money::ZERO {
            let opposites = amounts.entry((booking.amount.0.abs(), &booking.currency)).or_default();
            if booking.amount < Money::ZERO { &mut opposites.0 } else { &mut opposites.1 }.push(index);
        }
    }
    let mut pairs = Vec::new();
    for (leaving, arriving) in amounts.values() {
        for &out in leaving {
            let days = |index: usize| (bookings[index].day.0 - bookings[out].day.0).num_days();
            let first = arriving.partition_point(|index| days(*index) < -TRANSFER_DAYS);
            for &into in arriving[first..].iter().take_while(|index| days(**index) <= TRANSFER_DAYS) {
                if can_be_one_transfer(&bookings[out], &bookings[into], &ibans) {
                    pairs.push((days(into).abs(), days(into) < 0, out, into));
                }
            }
        }
    }
    // each booking belongs to one transfer, and the nearest two find each other first
    pairs.sort_unstable();
    let mut paired = HashSet::new();
    for (_, _, out, into) in pairs {
        if !paired.contains(&out) && !paired.contains(&into) {
            paired.extend([out, into]);
            for (index, other) in [(out, into), (into, out)] {
                let other = bookings[other].account_id;
                bookings[index].own_transfer = true;
                bookings[index].other_account = Some(other);
            }
        }
    }
}

fn can_be_one_transfer(out: &Booking, into: &Booking, ibans: &HashMap<i32, &String>) -> bool {
    // an IBAN that is not known can only be that of an account without one
    let fits = |booking: &Booking, other: &Booking| match (&booking.iban, ibans.get(&other.account_id)) {
        (Some(named), Some(actual)) => named == *actual,
        (Some(named), None) => !ibans.values().any(|iban| *iban == named),
        (None, _) => true,
    };
    out.account_id != into.account_id && fits(out, into) && fits(into, out)
}

// --- who is paid -------------------------------------------------------------------------------------------------------

/// Which bookings have the same counterparty, although its name differs.
#[derive(Clone, Debug, Default)]
pub struct Payees {
    /// Group of each booking
    pub group: Vec<usize>,
    /// Name to show for each booking
    pub name: Vec<String>,
}

/// Two bookings have the same payee if they share the IBAN or the name, or if one name only adds something at the end,
/// such as a city. If several payees begin with the short name, it could be any of them: "Hans" is neither "Hans Meier"
/// nor "Hans Schulz". A payment service is not the payee if the text names the shop.
pub fn payees(bookings: &[Booking]) -> Payees {
    let mut groups = Groups::default();
    let mut names = Vec::with_capacity(bookings.len());
    let mut keys = Vec::with_capacity(bookings.len());
    let mut known: HashMap<Vec<String>, usize> = HashMap::new();
    for booking in bookings {
        let (name, key, has_iban) = payee(booking);
        let words = key.map(|key| *known.entry(key).or_insert_with(|| groups.add()));
        let number = booking.iban.as_ref().filter(|_| has_iban).map(|iban| vec![format!("iban {iban}")]);
        let number = number.map(|key| *known.entry(key).or_insert_with(|| groups.add()));
        if let (Some(words), Some(number)) = (words, number) {
            groups.join(words, number);
        }
        keys.push(words.or(number).unwrap_or_else(|| groups.add()));
        names.push(name);
    }
    let mut longer: BTreeMap<&[String], Vec<usize>> = BTreeMap::new();
    for (key, group) in &known {
        let shorter = (1..key.len()).map(|length| &key[..length]).filter(|start| start.concat().len() >= 3);
        for start in shorter.filter(|start| known.contains_key(*start)) {
            longer.entry(start).or_default().push(*group);
        }
    }
    // the longest first, so that names which only add more and more are one payee by then
    let mut short: Vec<_> = longer.into_iter().collect();
    short.sort_by_key(|(start, _)| std::cmp::Reverse(start.len()));
    for (start, longer) in short {
        let longer: HashSet<usize> = longer.into_iter().map(|group| groups.find(group)).collect();
        if let Some(only) = only(longer) {
            groups.join(only, known[start]);
        }
    }
    Payees { group: keys.into_iter().map(|key| groups.find(key)).collect(), name: names }
}

/// Name to show, words that identify the payee, and whether the IBAN is its own.
pub(super) fn payee(booking: &Booking) -> (String, Option<Vec<String>>, bool) {
    let name = booking.counterparty.as_deref().unwrap_or_default();
    // without a name, the text may begin with the payment service
    let service = if name.is_empty() { &booking.text } else { name };
    if is_payment_service(service) {
        return match merchant(service, &booking.text) {
            Some(shop) => {
                let words = payee_words(&shop);
                (shop, Some(words), false)
            }
            None => (shortened(service), Some(payee_words(service).into_iter().take(2).collect()), false),
        };
    }
    if !name.is_empty() {
        return (name.to_string(), Some(payee_words(name)).filter(|words| !words.is_empty()), true);
    }
    if let Some(iban) = &booking.iban {
        return (format!("IBAN …{}", &iban[iban.len() - 4..]), None, true);
    }
    let words: Vec<String> = payee_words(&booking.text).into_iter().take(4).collect();
    (shortened(&booking.text), Some(words).filter(|words| !words.is_empty()), false)
}

fn shortened(text: &str) -> String {
    let text = without_ibans(text);
    match text.char_indices().nth(60) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text,
    }
}

/// Sets that can be joined.
#[derive(Default)]
struct Groups(Vec<usize>);

impl Groups {
    fn add(&mut self) -> usize {
        self.0.push(self.0.len());
        self.0.len() - 1
    }

    fn find(&mut self, mut entry: usize) -> usize {
        while self.0[entry] != entry {
            self.0[entry] = self.0[self.0[entry]];
            entry = self.0[entry];
        }
        entry
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        self.0[a.max(b)] = a.min(b);
    }
}

// --- the tool ----------------------------------------------------------------------------------------------------------

/// Days for which an account has bookings. Nothing is known about the days outside.
pub fn known_days(plan: &Plan, account_id: Option<i32>) -> Vec<AccountBookings> {
    let accounts = plan.accounts.iter().filter(|account| account_id.is_none_or(|id| account.id == id));
    accounts
        .filter_map(|account| {
            let mut days = plan.bookings.iter().filter(|booking| booking.account_id == account.id).map(|one| one.day);
            let first = days.next()?;
            let last = days.next_back().unwrap_or(first);
            Some(AccountBookings { account: account.name.clone(), first, last })
        })
        .collect()
}

pub fn transactions(plan: &Plan, input: TransactionsInput) -> Result<TransactionsView> {
    let account = input.account.as_ref().map(|account| plan.account_called(account)).transpose()?;
    let account_id = account.map(|account| account.id);
    let items = input.budget_item.as_ref().map(|item| plan.found().versions(plan, item)).transpose()?;
    if input.from.zip(input.to).is_some_and(|(from, to)| to < from) {
        return Err("to is before from".to_string());
    }
    for (name, amount) in [("min_amount", input.min_amount), ("max_amount", input.max_amount)] {
        if amount.is_some_and(|amount| amount < Money::ZERO) {
            return Err(format!("{name} is without a sign. Use direction to get only what was paid or received"));
        }
    }
    if input.min_amount.zip(input.max_amount).is_some_and(|(min, max)| max < min) {
        return Err("max_amount is below min_amount".to_string());
    }
    let shared = |booking: &Booking| plan.account(booking.account_id).is_some_and(|account| account.shared);
    let search = input.search.as_deref().filter(|text| !text.trim().is_empty()).map(Search::new).transpose()?;
    let matches = |booking: &&Booking| {
        let size = Money(booking.amount.0.abs());
        // a joint account is not mine, so it only counts if it is asked for
        account_id.map_or(!shared(booking), |id| booking.account_id == id)
            && input.from.is_none_or(|from| booking.day >= from)
            && input.to.is_none_or(|to| booking.day <= to)
            && match input.direction {
                None => true,
                Some(Direction::In) => booking.amount > Money::ZERO,
                Some(Direction::Out) => booking.amount < Money::ZERO,
            }
            && input.min_amount.is_none_or(|min| size >= min)
            && input.max_amount.is_none_or(|max| size <= max)
            && items.as_ref().is_none_or(|items| plan.found().item_of(booking.id).is_some_and(|id| items.contains(&id)))
            && search.as_ref().is_none_or(|search| search.finds(booking))
    };
    // whoever asks for a saving or for transfers wants to see them
    let with_transfers = input.include_transfers || input.budget_item.is_some();
    let (found, transfers): (Vec<&Booking>, Vec<&Booking>) =
        plan.bookings.iter().filter(matches).partition(|booking| with_transfers || !booking.own_transfer);

    let limit = input.limit.unwrap_or(if input.group_by.is_some() { 0 } else { DEFAULT_LIMIT }).clamp(0, MAX_LIMIT);
    let listed = found.iter().rev().take(limit as usize).map(|booking| entry(plan, booking, input.show_ibans));
    let mut groups = input.group_by.map(|by| groups(plan, &found, by)).unwrap_or_default();
    let more_groups = groups.len().saturating_sub(MAX_GROUPS);
    if input.group_by == Some(TransactionGroupBy::Month) {
        groups.drain(..more_groups);
    }
    groups.truncate(MAX_GROUPS);
    Ok(TransactionsView {
        total: totals(&found),
        other_currencies: other_currencies(&found),
        own_transfers_left_out: (!transfers.is_empty()).then(|| totals(&transfers)),
        groups,
        more_groups: more_groups as i32,
        transactions: listed.collect(),
        known_days: known_days(plan, account_id),
    })
}

/// Text to look for, in any spelling of accents and case; or an IBAN.
struct Search {
    text: String,
    iban: Option<String>,
}

impl Search {
    fn new(text: &str) -> Result<Self> {
        let words = words(text).join(" ");
        if words.is_empty() {
            return Err(format!("search needs at least one letter or digit, '{}' has none", text.trim()));
        }
        Ok(Search { text: words, iban: iban(text) })
    }

    /// Also parts of words, but words that belong together have to stand together.
    fn finds(&self, booking: &Booking) -> bool {
        booking.searchable().contains(&self.text) || (self.iban.is_some() && self.iban == booking.iban)
    }
}

/// Euros only; amounts in other currencies cannot be added to them.
fn totals(bookings: &[&Booking]) -> BookingTotals {
    let sum = |incoming: bool| {
        bookings
            .iter()
            .filter(move |one| one.in_euros() && (one.amount > Money::ZERO) == incoming)
            .map(|one| one.amount)
    };
    let (money_in, money_out) = (sum(true).sum::<Money>(), -sum(false).sum::<Money>());
    BookingTotals { count: bookings.len() as i32, money_in, money_out, net: money_in - money_out }
}

fn other_currencies(bookings: &[&Booking]) -> Vec<CurrencyTotal> {
    let mut sums: BTreeMap<&str, CurrencyTotal> = BTreeMap::new();
    for booking in bookings.iter().filter(|booking| !booking.in_euros()) {
        let sum = sums.entry(&booking.currency).or_insert_with(|| CurrencyTotal {
            currency: booking.currency.clone(),
            money_in: Money::ZERO,
            money_out: Money::ZERO,
        });
        if booking.amount > Money::ZERO {
            sum.money_in += booking.amount;
        } else {
            sum.money_out += -booking.amount;
        }
    }
    sums.into_values().collect()
}

fn entry(plan: &Plan, booking: &Booking, show_ibans: bool) -> TransactionEntry {
    let name = |id: i32| plan.account(id).map(|account| account.name.clone());
    TransactionEntry {
        id: booking.id,
        date: booking.day,
        account: name(booking.account_id).unwrap_or_default(),
        amount: booking.amount,
        currency: booking.currency.clone(),
        counterparty: booking.counterparty.clone(),
        iban: booking.iban.clone().filter(|_| show_ibans),
        text: if show_ibans { booking.text.clone() } else { without_ibans(&booking.text) },
        mandate_reference: booking.mandate.clone().filter(|_| show_ibans),
        own_transfer: booking.own_transfer,
        other_account: booking.other_account.and_then(name),
        budget_item: plan.found().item_of(booking.id).and_then(|id| plan.item(id)).map(|item| item.name.clone()),
    }
}

/// Months in order, everything else with the largest amount first.
fn groups(plan: &Plan, bookings: &[&Booking], by: TransactionGroupBy) -> Vec<TransactionGroup> {
    let mut groups: BTreeMap<String, (Option<String>, Vec<&Booking>)> = BTreeMap::new();
    let payees = (by == TransactionGroupBy::Counterparty)
        .then(|| payees(&bookings.iter().map(|booking| (*booking).clone()).collect::<Vec<_>>()));
    for (index, booking) in bookings.iter().enumerate() {
        let (key, label) = match &payees {
            Some(payees) => (payees.group[index].to_string(), Some(payees.name[index].clone())),
            None if by == TransactionGroupBy::Month => (booking.day.month().to_string(), None),
            None => {
                let item = plan.found().item_of(booking.id).and_then(|id| plan.item(id));
                (item.map_or_else(|| "not in the plan".to_string(), |item| item.name.clone()), None)
            }
        };
        let group = groups.entry(key).or_default();
        // the newest name is the one to recognise
        group.0 = label;
        group.1.push(booking);
    }
    let mut groups: Vec<_> = groups
        .into_iter()
        .map(|(key, (label, bookings))| TransactionGroup { label: label.unwrap_or(key), total: totals(&bookings) })
        .collect();
    if by != TransactionGroupBy::Month {
        groups.sort_by_key(|group| std::cmp::Reverse(group.total.money_in.max(group.total.money_out)));
    }
    groups
}

#[cfg(test)]
mod tests {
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

    fn day(text: &str) -> Day {
        text.parse().unwrap()
    }

    /// The accounts Main, Pot and Joint, which is shared.
    fn database() -> SqliteConnection {
        let mut connection = test_connection();
        for (name, shared) in [("Main", false), ("Pot", false), ("Joint", true)] {
            run(&mut connection, "set_account", json!({ "name": name, "shared": shared })).unwrap();
        }
        connection
    }

    /// Rows are stored directly, in the way the bank sync and the file import of the app do it.
    fn store(connection: &mut SqliteConnection, account: i32, date: &str, cents: i32, debtor: Side, creditor: Side) {
        diesel::insert_into(transactions::table)
            .values((
                transactions::bank_account_id.eq(account),
                transactions::booking_date.eq(date),
                transactions::amount_minor.eq(cents),
                transactions::currency_code.eq("EUR"),
                transactions::booking_text.eq("SEPA"),
                (transactions::debtor_name.eq(debtor.0), transactions::debtor_iban.eq(debtor.1)),
                (transactions::creditor_name.eq(creditor.0), transactions::creditor_iban.eq(creditor.1)),
            ))
            .execute(connection)
            .unwrap();
    }

    fn side(name: &str, iban: &str) -> Side {
        let filled = |text: &str| Some(text.to_string()).filter(|text| !text.is_empty());
        (filled(name), filled(iban))
    }

    fn plan(connection: &mut SqliteConnection) -> Plan {
        store::load(connection, day("2026-12-31")).unwrap()
    }

    #[rstest]
    // a bank file: the account itself is always the debtor
    #[case::file_out(-100, ("Me", OWN), ("Shop", OTHER), ("Shop", OTHER))]
    #[case::file_in(100, ("Me", OWN), ("Employer", OTHER), ("Employer", OTHER))]
    // GoCardless: whoever pays is the debtor
    #[case::sync_out(-100, ("Me", OWN), ("Shop", OTHER), ("Shop", OTHER))]
    #[case::sync_in(100, ("Employer", OTHER), ("Me", OWN), ("Employer", OTHER))]
    // account numbers missing on one side or both
    #[case::sync_in_own_missing(100, ("Employer", OTHER), ("", ""), ("Employer", OTHER))]
    #[case::sync_in_other_missing(100, ("Employer", ""), ("Me", OWN), ("Employer", ""))]
    #[case::out_without_numbers(-100, ("Me", ""), ("Shop", ""), ("Shop", ""))]
    #[case::in_without_numbers(100, ("Employer", ""), ("Me", ""), ("Employer", ""))]
    #[case::file_in_without_numbers(100, ("Me", ""), ("Employer", ""), ("Employer", ""))]
    #[case::only_the_shop(-100, ("", ""), ("Shop", ""), ("Shop", ""))]
    #[case::nobody(-100, ("Me", OWN), ("", ""), ("", ""))]
    // to myself at another bank
    #[case::same_name(-100, ("Me", OWN), ("Me", OTHER), ("Me", OTHER))]
    fn the_counterparty_is_the_other_side(
        #[case] cents: i32,
        #[case] debtor: (&str, &str),
        #[case] creditor: (&str, &str),
        #[case] expected: (&str, &str),
    ) {
        let mut connection = database();
        // shows that "Me" and OWN are the account itself, if the row in question does not
        store(&mut connection, 1, "2026-01-02", -5, side("Me", OWN), side("Bakery", ""));
        store(&mut connection, 1, "2026-01-05", cents, side(debtor.0, debtor.1), side(creditor.0, creditor.1));
        let plan = plan(&mut connection);
        let booking = &plan.bookings[1];
        assert_eq!((booking.counterparty.clone(), booking.iban.clone()), side(expected.0, expected.1));
        assert_eq!(booking.amount, Money(cents.into()));
    }

    /// MT940 files name the account by bank code and number, also if its IBAN is known.
    #[rstest]
    #[case::incoming(100, ("Employer", OTHER), ("Employer", OTHER))]
    #[case::incoming_without_iban(100, ("Employer", ""), ("Employer", ""))]
    #[case::outgoing(-100, ("Shop", OTHER), ("Shop", OTHER))]
    #[case::nobody(100, ("", ""), ("", ""))]
    fn the_account_number_of_a_file_is_the_account_itself(
        #[case] cents: i32,
        #[case] creditor: (&str, &str),
        #[case] expected: (&str, &str),
    ) {
        for own_iban in [Value::Null, json!(OWN)] {
            let mut connection = database();
            run(&mut connection, "set_account", json!({ "name": "Main", "iban": own_iban })).unwrap();
            let own = side("", "12345678/0000000001");
            store(&mut connection, 1, "2026-01-05", cents, own, side(creditor.0, creditor.1));
            let booking = &plan(&mut connection).bookings[0];
            assert_eq!((booking.counterparty.clone(), booking.iban.clone()), side(expected.0, expected.1));
        }
    }

    /// Name and IBAN of the debtor, then of the creditor.
    type Sides = ((&'static str, &'static str), (&'static str, &'static str));

    /// Nothing ever leaves the pot, so the statement alone does not say which side it is.
    #[rstest]
    #[case::file_from_main([(("Pot", OTHER), ("Me", OWN)), (("Pot", OTHER), ("Me", OWN))])]
    #[case::sync_from_main([(("Me", OWN), ("Pot", OTHER)), (("Me", OWN), ("Pot", OTHER))])]
    #[case::file_with_interest([(("Pot", OTHER), ("Me", OWN)), (("Pot", OTHER), ("Bank", "DE1"))])]
    #[case::sync_with_interest([(("Me", OWN), ("Pot", OTHER)), (("Bank", "DE1"), ("Pot", OTHER))])]
    fn a_pot_that_only_receives_money(#[case] rows: [Sides; 2]) {
        let mut connection = database();
        store(&mut connection, 1, "2026-01-05", -5000, side("Me", OWN), side("Pot", OTHER));
        for (day, (debtor, creditor)) in ["2026-01-05", "2026-01-30"].into_iter().zip(rows) {
            store(&mut connection, 2, day, 5000, side(debtor.0, debtor.1), side(creditor.0, creditor.1));
        }
        let plan = plan(&mut connection);
        let of_pot: Vec<_> = plan.bookings.iter().filter(|booking| booking.account_id == 2).collect();
        assert!(of_pot.iter().all(|booking| booking.counterparty.as_deref() != Some("Pot")), "{of_pot:?}");
        assert!(of_pot[0].own_transfer && plan.bookings[0].own_transfer);
    }

    #[test]
    fn deleted_and_undated_transactions_are_left_out() {
        let mut connection = database();
        for date in ["2026-01-02", "03.01.2026", "2026-01-04T10:00:00Z", "", "2026-02-30"] {
            store(&mut connection, 1, date, -5, side("", ""), side("Bakery", ""));
        }
        diesel::update(transactions::table.find(1))
            .set(transactions::deleted_at.eq("2026-01-09"))
            .execute(&mut connection)
            .unwrap();
        let days: Vec<_> = plan(&mut connection).bookings.iter().map(|booking| booking.day).collect();
        assert_eq!(days, [day("2026-01-04")]);
    }

    // --- transfers ---

    /// Account, day in January, euros, what the user said.
    type Short = (i32, i32, f64, Option<bool>);

    /// For each booking the other account of the transfer, 0 if it is unknown, or nothing if it is none.
    fn transfers(rows: &[Short]) -> Vec<Option<i32>> {
        let mut bookings: Vec<Booking> = (1..)
            .zip(rows)
            .map(|(id, (account_id, date, euros, _))| Booking {
                id,
                account_id: *account_id,
                day: day(&format!("2026-01-{date:02}")),
                amount: Money::from_euros(*euros),
                currency: "EUR".to_string(),
                ..Default::default()
            })
            .collect();
        let said = (1..).zip(rows).filter_map(|(id, row)| Some((id, row.3?))).collect();
        mark_own_transfers(&mut bookings, &[(1, None), (2, None), (3, None)], &said);
        bookings.iter().map(|one| one.own_transfer.then_some(one.other_account.unwrap_or(0))).collect()
    }

    #[rstest]
    #[case::same_day(&[(1, 5, -50.0, None), (2, 5, 50.0, None)], &[Some(2), Some(1)])]
    #[case::three_days(&[(1, 5, -50.0, None), (2, 8, 50.0, None)], &[Some(2), Some(1)])]
    #[case::too_late(&[(1, 5, -50.0, None), (2, 9, 50.0, None)], &[None, None])]
    #[case::same_account(&[(1, 5, -50.0, None), (1, 5, 50.0, None)], &[None, None])]
    #[case::other_amount(&[(1, 5, -50.0, None), (2, 5, 50.01, None)], &[None, None])]
    #[case::joint_account(&[(1, 5, -50.0, None), (9, 5, 50.0, None)], &[None, None])]
    // several opposites: the nearest day first, each booking once
    #[case::nearest(
        &[(1, 5, -50.0, None), (2, 5, 50.0, None), (3, 7, 50.0, None), (1, 7, -50.0, None)],
        &[Some(2), Some(1), Some(1), Some(3)]
    )]
    #[case::one_too_many(
        &[(1, 5, -50.0, None), (2, 5, 50.0, None), (3, 6, 50.0, None)],
        &[Some(2), Some(1), None]
    )]
    #[case::money_passed_on(
        &[(1, 5, -50.0, None), (2, 5, 50.0, None), (2, 6, -50.0, None), (3, 6, 50.0, None)],
        &[Some(2), Some(1), Some(3), Some(2)]
    )]
    // what the user said wins, also against a pair that would fit
    #[case::said_no(&[(1, 5, -50.0, Some(false)), (2, 5, 50.0, None)], &[None, None])]
    #[case::said_yes(&[(1, 5, -50.0, Some(true))], &[Some(0)])]
    #[case::said_yes_with_opposite(&[(1, 5, -50.0, Some(true)), (2, 6, 50.0, Some(true))], &[Some(2), Some(1)])]
    fn transfers_are_pairs(#[case] rows: &[Short], #[case] expected: &[Option<i32>]) {
        assert_eq!(transfers(rows), expected);
    }

    #[test]
    fn an_iban_shows_a_transfer_without_the_other_booking() {
        let mut connection = database();
        run(&mut connection, "set_account", json!({ "id": 2, "iban": "DE52 0000 0000 0000 0000 03" })).unwrap();
        store(&mut connection, 1, "2026-01-05", -5000, side("Me", OWN), side("Me", OTHER));
        // the same amount arrives elsewhere by chance, but the IBAN says where it went
        run(&mut connection, "set_account", json!({ "name": "Third" })).unwrap();
        store(&mut connection, 4, "2026-01-05", 5000, side("Friend", ""), side("", ""));
        let plan = plan(&mut connection);
        let other: Vec<_> = plan.bookings.iter().map(|one| (one.own_transfer, one.other_account)).collect();
        assert_eq!(other, [(true, Some(2)), (false, None)]);
    }

    // --- the tool ---

    fn spending() -> SqliteConnection {
        let mut connection = database();
        let rows = json!([
            { "date": "2026-10-28", "amount": 3100, "counterparty": "Employer" },
            { "date": "2026-11-02", "amount": -40.5, "counterparty": "FRISCHMARKT SAGT DANKE//MUSTERSTADT/DE" },
            { "date": "2026-11-05", "amount": -200, "text": "Savings" },
            { "date": "2026-11-09", "amount": -19.5, "counterparty": "Frischmarkt", "counterparty_iban": OTHER,
              "text": "Card payment, IBAN DE09 0000 0000 0000 0000 01" },
            { "date": "2026-11-20", "amount": -7, "currency": "USD", "counterparty": "Café Crème" },
            { "date": "2026-12-01", "amount": 5, "counterparty": "Frischmarkt", "text": "Refund" },
        ]);
        run(&mut connection, "import_transactions", json!({ "account": "Main", "transactions": rows })).unwrap();
        let rows = json!([{ "date": "2026-11-06", "amount": 200, "text": "Savings" }]);
        run(&mut connection, "import_transactions", json!({ "account": 2, "transactions": rows })).unwrap();
        let rows = json!([{ "date": "2026-11-07", "amount": -999, "counterparty": "Furniture" }]);
        run(&mut connection, "import_transactions", json!({ "account": "joint", "transactions": rows })).unwrap();
        connection
    }

    fn ask(connection: &mut SqliteConnection, input: Value) -> Value {
        run(connection, "transactions", input).unwrap()
    }

    #[test]
    fn spending_of_a_month_leaves_out_transfers_and_joint_accounts() {
        let november = ask(&mut spending(), json!({ "from": "2026-11-01", "to": "2026-11-30" }));
        assert_eq!(november["total"], json!({ "count": 3, "money_in": 0.0, "money_out": 60.0, "net": -60.0 }));
        assert_eq!(november["other_currencies"], json!([{ "currency": "USD", "money_in": 0.0, "money_out": 7.0 }]));
        let transfers = json!({ "count": 2, "money_in": 200.0, "money_out": 200.0, "net": 0.0 });
        assert_eq!(november["own_transfers_left_out"], transfers);
        assert_eq!(november["transactions"].as_array().unwrap().len(), 3);
        assert_eq!(
            november["known_days"][0],
            json!({ "account": "Main", "first": "2026-10-28", "last": "2026-12-01" })
        );
    }

    #[rstest]
    #[case::search(json!({ "search": "frischMARKT" }), 3)]
    #[case::accents(json!({ "search": "cafe creme" }), 1)]
    #[case::iban(json!({ "search": OTHER }), 1)]
    #[case::direction(json!({ "direction": "in" }), 2)]
    #[case::amounts(json!({ "min_amount": 5, "max_amount": 20 }), 3)]
    #[case::transfers(json!({ "include_transfers": true }), 7)]
    #[case::account(json!({ "account": "Joint" }), 1)]
    #[case::account_id(json!({ "account": 2, "include_transfers": true }), 1)]
    #[case::nothing(json!({ "search": "Zoo" }), 0)]
    #[case::empty_search(json!({ "search": " " }), 5)]
    fn filters(#[case] input: Value, #[case] count: i32) {
        assert_eq!(ask(&mut spending(), input)["total"]["count"], count);
    }

    #[test]
    fn the_total_covers_what_is_not_listed() {
        let found = ask(&mut spending(), json!({ "limit": 1 }));
        assert_eq!((found["total"]["count"].as_i64(), found["transactions"].as_array().unwrap().len()), (Some(5), 1));
        // newest first
        assert_eq!(found["transactions"][0]["text"], "Refund");
    }

    #[test]
    fn groups_add_up() {
        let mut connection = spending();
        let months = ask(&mut connection, json!({ "group_by": "month" }));
        let labels: Vec<_> = months["groups"].as_array().unwrap().iter().map(|group| &group["label"]).collect();
        assert_eq!(labels, ["2026-10", "2026-11", "2026-12"]);
        assert_eq!(months["transactions"], json!([]));
        let payees = ask(&mut connection, json!({ "group_by": "counterparty", "direction": "out" }));
        assert_eq!(payees["groups"][0]["total"]["money_out"], 60.0);
        assert_eq!(payees["groups"][0]["label"], "Frischmarkt");
    }

    #[test]
    fn the_newest_months_are_shown() {
        let mut connection = database();
        let rows: Vec<Value> = (0..108)
            .map(|month| json!({ "date": format!("{}-{:02}-10", 2018 + month / 12, month % 12 + 1), "amount": -20 }))
            .collect();
        run(&mut connection, "import_transactions", json!({ "account": "Main", "transactions": rows })).unwrap();
        let months = ask(&mut connection, json!({ "group_by": "month" }));
        let groups = months["groups"].as_array().unwrap();
        assert_eq!((groups.len(), &months["more_groups"]), (100, &json!(8)));
        assert_eq!((&groups[0]["label"], &groups[99]["label"]), (&json!("2018-09"), &json!("2026-12")));
    }

    #[test]
    fn ibans_are_only_shown_on_request() {
        let mut connection = spending();
        let hidden = ask(&mut connection, json!({ "include_transfers": true })).to_string();
        assert!(!hidden.contains(OTHER) && !hidden.contains("0000 0000") && hidden.contains("IBAN …0001"), "{hidden}");
        assert!(ask(&mut connection, json!({ "show_ibans": true })).to_string().contains(OTHER));
    }

    /// Names, some with an IBAN, and which of them are the same payee.
    #[rstest]
    #[case::city(&[("Frischmarkt", ""), ("Frischmarkt Musterstadt", "")], &[0, 0])]
    #[case::different_people(&[("Hans", ""), ("Hans Meier", ""), ("Hans Schulz", "")], &[0, 1, 2])]
    #[case::in_any_order(&[("Hans Schulz", ""), ("Hans", ""), ("Hans Meier", "")], &[0, 1, 2])]
    #[case::one_person(&[("Hans", ""), ("Hans Meier", ""), ("Erika Schulz", "")], &[0, 0, 2])]
    // the longer ones do not contradict each other
    #[case::more_and_more(&[("Hans", ""), ("Hans Meier", ""), ("Hans Meier Musterstadt", "")], &[0, 0, 0])]
    #[case::same_iban(&[("Hans", ""), ("Hans Meier", OTHER), ("Hans M.", OTHER)], &[0, 0, 0])]
    #[case::only_the_middle_one(
        &[("Hans", ""), ("Hans Meier", ""), ("Hans Meier Musterstadt", ""), ("Hans Schulz", "")],
        &[0, 1, 1, 3]
    )]
    #[case::too_short(&[("Al", ""), ("Al Meier", "")], &[0, 1])]
    fn a_short_name_joins_the_only_longer_one(#[case] names: &[(&str, &str)], #[case] expected: &[usize]) {
        let booking = |(name, iban): &(&str, &str)| {
            let (counterparty, iban) = side(name, iban);
            Booking { counterparty, iban, ..Default::default() }
        };
        let group = payees(&names.iter().map(booking).collect::<Vec<_>>()).group;
        let first = |one: &usize| group.iter().position(|other| other == one).unwrap();
        assert_eq!(group.iter().map(first).collect::<Vec<_>>(), expected);
    }

    #[rstest]
    #[case::stars(json!({ "search": "***" }), "letter or digit")]
    #[case::euro(json!({ "search": "€" }), "letter or digit")]
    #[case::negative_min(json!({ "min_amount": -100, "max_amount": -50 }), "min_amount")]
    #[case::negative_max(json!({ "max_amount": -50 }), "max_amount")]
    #[case::nothing_between(json!({ "min_amount": 500, "max_amount": 100 }), "below min_amount")]
    fn what_cannot_be_meant_is_an_error(#[case] input: Value, #[case] problem: &str) {
        let error = run(&mut spending(), "transactions", input).unwrap_err();
        assert!(error.contains(problem), "{error}");
    }

    #[test]
    fn says_what_does_not_exist() {
        let mut connection = spending();
        let mut problem = |input| run(&mut connection, "transactions", input).unwrap_err();
        assert!(problem(json!({ "account": "Nowhere" })).contains("Nowhere"));
        assert!(problem(json!({ "budget_item": "Nothing" })).contains("Nothing"));
        assert!(problem(json!({ "from": "2026-02-01", "to": "2026-01-01" })).contains("before"));
    }
}
