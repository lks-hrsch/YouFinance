//! Which bookings belong to which item of the budget, and what follows from them: when an item is due, whether a bill is
//! booked, and what it really costs.
//!
//! An item finds its bookings, strongest evidence first, by
//!
//! 1. its `payee`, which somebody set,
//! 2. its name in the counterparty or the text, or for a saving the account of its pot,
//! 3. one word of its name, such as "internet", if amount and rhythm fit as well,
//! 4. the exact amount in the same rhythm, if only one payment and only one item fit.
//!
//! What is ambiguous stays open and is listed with its candidates. A rhythm can only be seen after some bookings, but the
//! plan knows it: so for a bill every 6 or 12 months, or one with a `payee`, a single booking is enough.
//!
//! Nothing of this is entered, so it is kept apart from the items, see [`Found`].

use std::{
    cell::LazyCell,
    collections::{
        BTreeMap,
        HashMap,
        HashSet,
    },
};

use super::{
    bookings::Booking,
    budget::due_dates,
    inputs::*,
    model::*,
    names::*,
    plan::*,
    recurring::*,
    reserve::working_day,
    types::*,
    views::*,
};

/// Largest ratio of a booked and a planned amount, if the name fits
const NEAR: f64 = 1.25;
/// The same if the payee was set
const FAR: f64 = 2.0;
/// Days that a bill can come later than one interval after the one before
const LATE_DAYS: i64 = 14;
/// For a bill every 6 or 12 months. As long as an overdue bill counts as open
const LONG_INTERVAL_LATE_DAYS: i64 = OPEN_DAYS;
/// Days for which a bill that is not booked is still expected
pub const OPEN_DAYS: i64 = 31;
/// Days after the last payment, after which another one to the same payee is a new contract and no final bill
const BREAK_DAYS: i64 = 120;
/// Days after a whole interval for which the last payment of the others still says when they pay
const REPAID_DAYS: i64 = 60;
const MAX_CANDIDATES: usize = 3;

/// What the bookings say. It is worked out for every question and never stored.
#[derive(Clone, Debug, Default)]
pub struct Found {
    pub streams: Vec<Stream>,
    /// Items that are in force and have no bookings
    pub open: Vec<OpenItem>,
    matches: Vec<Match>,
    by_item: HashMap<i32, usize>,
    by_booking: HashMap<i32, usize>,
    by_stream: HashMap<usize, usize>,
    /// Of split items, by id
    repaid: HashMap<i32, Repaid>,
}

/// How the others paid their part of a split bill the last time.
#[derive(Clone, Copy, Debug)]
struct Repaid {
    /// After the due date, or after the same day of the month if they pay every month
    days_after: i32,
    every_month: bool,
}

#[derive(Clone, Debug)]
struct Match {
    /// All versions of the item
    items: Vec<i32>,
    by: MatchedBy,
    stream: Option<usize>,
    /// Positions in the list of bookings, oldest first
    bookings: Vec<usize>,
    /// Belong to the item as well, but are no evidence for a bill, such as a final bill or those of earlier years
    others: Vec<usize>,
    /// The bookings follow the rhythm of the item, so they say when it is due
    regular: bool,
    interval: i32,
    due_date: Option<Day>,
    debit: Option<Debit>,
}

// --- what follows from it ----------------------------------------------------------------------------------------------

impl Found {
    fn of_item(&self, id: i32) -> Option<&Match> {
        self.by_item.get(&id).map(|index| &self.matches[*index])
    }

    /// One version of the item a booking belongs to.
    pub fn item_of(&self, booking_id: i32) -> Option<i32> {
        self.by_booking.get(&booking_id).and_then(|index| self.matches[*index].items.last()).copied()
    }

    /// Item and evidence of a stream.
    pub fn item_of_stream(&self, stream: usize) -> Option<(i32, MatchedBy)> {
        let found = &self.matches[*self.by_stream.get(&stream)?];
        Some((*found.items.last()?, found.by))
    }

    /// Ids of all versions of an item, by name or id.
    pub fn versions(&self, plan: &Plan, called: &NameOrId) -> Result<HashSet<i32>, String> {
        let families = families(&plan.items);
        let ids = |family: &Vec<&Row<BudgetItem>>| family.iter().map(|item| item.id).collect::<Vec<_>>();
        let named: HashSet<i32> =
            families.iter().filter(|family| same_name(&family[0].name, &called.0)).flat_map(&ids).collect();
        if !named.is_empty() {
            return Ok(named);
        }
        let id: Option<i32> = called.0.trim().parse().ok();
        let family = families.iter().find(|family| family.iter().any(|item| Some(item.id) == id));
        family.map(|family| ids(family).into_iter().collect()).ok_or(format!("there is no budget item '{called}'"))
    }
}

/// The item with what the bookings answer: a due date if none is entered, and whether the full amount is debited.
pub fn completed(plan: &Plan, item: &Row<BudgetItem>) -> Row<BudgetItem> {
    let mut completed = item.clone();
    if let Some(found) = plan.found().of_item(item.id) {
        if found.interval == item.interval_months {
            completed.data.due_date = item.due_date.or(found.due_date);
        }
        if item.split_by > 1.0 {
            completed.data.debit = item.debit.or(found.debit);
        }
    }
    if completed.debit == Some(Debit::Full) {
        let repaid = plan.found().repaid.get(&item.id).map(|repaid| repaid.days_after);
        completed.data.others_pay_days_after = item.others_pay_days_after.or(repaid);
    }
    completed
}

/// In how many monthly parts the others pay for a bill.
pub fn parts_of_the_others(plan: &Plan, item: &Row<BudgetItem>) -> i32 {
    let entered = plan.item(item.id).is_some_and(|item| item.others_pay_days_after.is_some());
    let every_month = plan.found().repaid.get(&item.id).is_some_and(|repaid| repaid.every_month);
    if every_month && !entered { item.interval_months } else { 1 }
}

/// The due date is not entered, but taken from the bookings.
pub fn is_due_by_bookings(plan: &Plan, id: i32) -> bool {
    plan.item(id).is_some_and(|item| item.due_date.is_none() && completed(plan, item).due_date.is_some())
}

/// What is known about one bill of an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BillState {
    Booked,
    /// The bookings go on after the day of the bill, or it is only a few days late, and it is not among them
    Open,
    /// The item has no bookings, or they end before the bill
    Unknown,
}

/// Whether the bill that is due on a day was booked up to another day. A booking belongs to the nearest due date.
pub fn bill_state(plan: &Plan, item: &Row<BudgetItem>, due: Day, by: Day) -> BillState {
    let Some(found) = plan.found().of_item(item.id).filter(|found| found.regular) else { return BillState::Unknown };
    let days = |a: Day, b: Day| (b.0 - a.0).num_days();
    let due = working_day(due);
    // half an interval in both directions
    let near = (i64::from(item.interval_months) * 15).min(45);
    if days(by, due) >= near {
        return BillState::Unknown;
    }
    let booked: Vec<Day> =
        found.bookings.iter().map(|index| plan.bookings[*index].day).filter(|day| *day <= by).collect();
    if booked.iter().any(|day| days(*day, due).abs() < near) {
        return BillState::Booked;
    }
    let ended = found.stream.is_some_and(|stream| plan.found().streams[stream].has_ended());
    let account = found.bookings.last().map(|index| plan.bookings[*index].account_id);
    let known_until = plan.bookings.iter().rev().find(|booking| Some(booking.account_id) == account);
    let seen = known_until.is_some_and(|booking| booking.day >= due) || days(due, by) <= GRACE_DAYS;
    // the first booking is where the history begins; and if later bills are booked, this one will not come any more
    let in_between = booked.first().is_some_and(|first| *first < due) && booked.iter().all(|day| *day < due);
    if seen && in_between && !ended && days(due, by) <= OPEN_DAYS {
        BillState::Open
    } else {
        BillState::Unknown
    }
}

/// What leaves or reaches the account with a bill, in all versions of an item.
fn leaves(plan: &Plan, version: &Row<BudgetItem>) -> Money {
    Money::from_cents(super::reserve::outflow(&completed(plan, version)))
}

/// Like the last payment, or as the plan says if it has a new amount since then.
pub fn next_amount(plan: &Plan, item: i32, last: (Day, Money), usual: Money, date: Day) -> Money {
    let versions = || plan.found().of_item(item).into_iter().flat_map(|found| &found.items);
    let on = |day: Day| versions().filter_map(|id| plan.item(*id)).find(|version| applies(version, day));
    match (on(last.0), on(date)) {
        (Some(then), Some(next)) if then.id != next.id && leaves(plan, then) == last.1 => leaves(plan, next),
        _ => usual,
    }
}

/// A bill that no stream expects, because it was booked too seldom so far.
pub struct SingleBill<'a> {
    pub item: &'a Row<BudgetItem>,
    /// The last one
    pub booking: &'a Booking,
    pub date: Day,
    pub amount: Money,
}

/// Bills that are still to be paid before a day, of items whose bookings say when they are due, but are no stream.
pub fn single_bills(plan: &Plan, before: Day) -> Vec<SingleBill<'_>> {
    let mut bills = Vec::new();
    for found in plan.found().matches.iter().filter(|found| found.regular && found.stream.is_none()) {
        let Some(booking) = found.bookings.last().map(|index| &plan.bookings[*index]) else { continue };
        for item in found.items.iter().filter_map(|id| plan.item(*id)) {
            let known = completed(plan, item);
            let days: Vec<Day> = open_dates(plan, &known).map(working_day).take_while(|date| *date < before).collect();
            let last = (booking.day, Money(booking.amount.0.abs()));
            bills.extend(days.into_iter().map(|date| {
                let amount = next_amount(plan, item.id, last, last.1, date);
                SingleBill { item, booking, date, amount }
            }));
        }
    }
    bills
}

/// The payments of the item are expected one by one: by its stream, or by [`single_bills`].
pub fn is_expected(plan: &Plan, item: &Row<BudgetItem>) -> bool {
    let found = plan.found().of_item(item.id).filter(|found| found.regular);
    found.is_some_and(|found| found.stream.is_none_or(|stream| !plan.found().streams[stream].has_ended()))
}

/// Due dates of an item that are still to be paid: those from today on that are not booked yet, and overdue ones.
pub fn open_dates<'a>(plan: &'a Plan, item: &'a Row<BudgetItem>) -> impl Iterator<Item = Day> + 'a {
    due_dates(item, plan.today.add_days(-OPEN_DAYS)).filter(|due| match bill_state(plan, item, *due, plan.today) {
        BillState::Booked => false,
        BillState::Open => true,
        BillState::Unknown => *due >= plan.today,
    })
}

/// Payments from my accounts that still come back and belong to no item. Interest on a loan is no gap in the plan: its
/// instalment covers it.
pub fn not_in_plan(plan: &Plan) -> impl Iterator<Item = &Stream> {
    plan.found().streams.iter().enumerate().filter_map(move |(index, stream)| {
        let account = plan.account(stream.account_id);
        let mine = account.is_some_and(|account| !account.shared && account.kind != AccountKind::Loan);
        let open = !stream.incoming && !stream.own_transfer && !stream.has_ended();
        let open = open && !plan.found().by_stream.contains_key(&index);
        (mine && open && stream.currency == "EUR").then_some(stream)
    })
}

/// What the bookings say about an item, to show next to it.
pub fn booked(plan: &Plan, item: &Row<BudgetItem>) -> Option<Booked> {
    let found = plan.found().of_item(item.id)?;
    let last = &plan.bookings[*found.bookings.last()?];
    let stream = found.stream.map(|stream| &plan.found().streams[stream]);
    let amount = stream.map_or(Money(last.amount.0.abs()), |stream| stream.last_amount);
    let completed = completed(plan, item);
    let due_date = completed.due_date.filter(|_| item.due_date.is_none());
    let seen_once = found.bookings.len() + found.others.len() == 1;
    Some(Booked {
        payee: stream.map_or_else(|| shown_name(last), |stream| stream.payee.clone()),
        account: plan.account(last.account_id).map(|account| account.name.clone()).unwrap_or_default(),
        matched_by: found.by,
        due_date,
        due_is_rough: due_date.is_some() && seen_once && item.interval_months >= 6,
        debit: completed.data.debit.filter(|_| item.debit.is_none()),
        others_pay_days_after: completed.data.others_pay_days_after.filter(|_| item.others_pay_days_after.is_none()),
        last: last.day,
        amount,
        varies: stream.is_some_and(|stream| stream.varies),
        amount_before: stream.and_then(|stream| stream.changed).map(|(amount, _)| amount),
        changed_on: stream.and_then(|stream| stream.changed).map(|(_, day)| day),
        planned_amount: planned_otherwise(plan, item, found),
        missing_since: stream.and_then(|stream| stream.missing_since),
        ended: stream.is_some_and(Stream::has_ended),
        transactions: {
            let mut all: Vec<usize> = found.bookings.iter().chain(&found.others).copied().collect();
            all.sort_unstable_by_key(|index| std::cmp::Reverse(*index));
            all.into_iter().take(24).map(|index| plan.bookings[index].id).collect()
        },
    })
}

pub fn shown_name(booking: &Booking) -> String {
    super::bookings::payees(std::slice::from_ref(booking)).name.remove(0)
}

/// The amount in the plan, if the bank books another one.
fn planned_otherwise(plan: &Plan, item: &Row<BudgetItem>, found: &Match) -> Option<Money> {
    let last = found.bookings.last().map(|index| &plan.bookings[*index])?;
    let stream = found.stream.map(|stream| &plan.found().streams[stream]);
    // nothing was booked for a version that starts later
    let starts_later = item.valid_from.is_some_and(|start| start > last.day);
    if !found.regular || starts_later || stream.is_some_and(|stream| stream.varies) {
        return None;
    }
    let booked = stream.map_or(Money(last.amount.0.abs()), |stream| stream.usual_amount);
    // a version that starts later knows the next price, and the one before the last booking knew the old one
    let versions = found.items.iter().filter_map(|id| plan.item(*id));
    let then = versions.clone().filter(|version| applies(version, last.day));
    let fits = |version: &BudgetItem| expected_amounts(version).iter().any(|(amount, _)| *amount == booked);
    if fits(item) || then.clone().any(|version| fits(version) && version.valid_to.is_some_and(|end| end < plan.today)) {
        return None;
    }
    let amounts = expected_amounts(item);
    amounts.into_iter().map(|(amount, _)| amount).min_by(|a, b| apart(*a, booked).total_cmp(&apart(*b, booked)))
}

// --- finding -----------------------------------------------------------------------------------------------------------

/// The versions of an item, oldest first. One starts after the one before has ended.
pub fn families(items: &[Row<BudgetItem>]) -> Vec<Vec<&Row<BudgetItem>>> {
    let mut sorted: Vec<&Row<BudgetItem>> = items.iter().collect();
    sorted.sort_by_key(|item| item.valid_from);
    let mut families: Vec<Vec<&Row<BudgetItem>>> = Vec::new();
    for item in sorted {
        let goes_on = |family: &Vec<&Row<BudgetItem>>| {
            let last = family[family.len() - 1];
            same_name(&last.name, &item.name)
                && last.valid_to.zip(item.valid_from).is_some_and(|(end, start)| end < start)
        };
        let same_place = |family: &Vec<&Row<BudgetItem>>| family[family.len() - 1].sort_order == item.sort_order;
        let place = families.iter().position(|family| goes_on(family) && same_place(family));
        match place.or_else(|| families.iter().position(goes_on)) {
            Some(place) => families[place].push(item),
            None => families.push(vec![item]),
        }
    }
    families
}

fn applies(item: &BudgetItem, day: Day) -> bool {
    item.valid_from.is_none_or(|from| from <= day) && item.valid_to.is_none_or(|to| day <= to)
}

/// What the bank books for an item. If nobody said whether the full amount of a split bill is debited, there are two
/// possibilities, and the bookings tell.
fn expected_amounts(item: &BudgetItem) -> Vec<(Money, Option<Debit>)> {
    let share = Money::from_cents(item.amount.cents() / item.split_by);
    match item.debit {
        _ if item.split_by <= 1.0 => vec![(item.amount, None)],
        Some(Debit::Full) => vec![(item.amount, None)],
        Some(Debit::Share) => vec![(share, None)],
        None => vec![(item.amount, Some(Debit::Full)), (share, Some(Debit::Share))],
    }
}

/// Ratio of two amounts, at least 1.
fn apart(a: Money, b: Money) -> f64 {
    a.max(b).cents() / a.min(b).cents().max(1.0)
}

/// How well an amount fits: 3 exactly, 2 nearly, 1 roughly, 0 not at all.
fn closeness(apart: f64) -> i32 {
    match apart {
        1.0 => 3,
        _ if apart <= NEAR => 2,
        _ if apart <= FAR => 1,
        _ => 0,
    }
}

/// The best of several fits. If the full amount and the share fit equally well, nobody knows which one is debited.
fn best_fit(fits: impl Iterator<Item = (i32, Option<Debit>)>) -> (i32, Option<Debit>) {
    let fits: Vec<_> = fits.collect();
    let best = fits.iter().map(|(fit, _)| *fit).max().unwrap_or_default();
    let mut debits = fits.iter().filter(|(fit, _)| *fit == best).filter_map(|(_, debit)| *debit);
    let first = debits.next();
    (best, first.filter(|first| debits.all(|other| other == *first)))
}

/// An item that looks for its bookings, in all its versions.
struct Seeker<'a> {
    versions: Vec<&'a Row<BudgetItem>>,
    /// The version in force today, or else the next one, or the last one
    current: &'a Row<BudgetItem>,
    in_force: bool,
    rules: Vec<PayeeRule>,
    /// Words of the name that say something
    name: Vec<String>,
    /// Account that pays, or for a saving the one that gets the money
    account: Option<i32>,
}

impl<'a> Seeker<'a> {
    fn new(plan: &Plan, versions: Vec<&'a Row<BudgetItem>>) -> Self {
        let in_force = versions.iter().copied().find(|version| applies(version, plan.today));
        let later = versions.iter().copied().find(|version| version.valid_from.is_some_and(|from| from > plan.today));
        let current = in_force.or(later).unwrap_or(versions[versions.len() - 1]);
        // an older version may not know the payee yet
        let payee = current.payee.as_deref().or_else(|| versions.iter().rev().find_map(|one| one.payee.as_deref()));
        let pot = current.pot.as_deref();
        let in_reserve = |pot: &str| plan.settings.reserve_pots.iter().any(|name| same_name(name, pot));
        let of_pot = pot.and_then(|pot| plan.pot(pot)).and_then(|pot| pot.account.as_deref());
        let account = pot.filter(|pot| in_reserve(pot)).and(plan.settings.reserve_account.as_deref()).or(of_pot);
        Seeker {
            current,
            in_force: in_force.is_some(),
            rules: payee.map(payee_rules).unwrap_or_default(),
            name: words(&current.name).into_iter().filter(|word| word.len() >= 3).collect(),
            account: account.and_then(|name| plan.account_named(name)).map(|account| account.id),
            versions,
        }
    }

    fn is_saving(&self) -> bool {
        self.current.kind == ItemKind::Saving
    }

    /// Costs that depend on behaviour have no bill.
    fn is_bill(&self) -> bool {
        self.current.cost_type != Some(CostType::Variable)
    }

    fn incoming(&self) -> bool {
        self.current.kind == ItemKind::Income
    }

    /// A transfer between my own accounts is no expense, but it can be a saving.
    fn can_be(&self, incoming: bool, currency: &str, own_transfer: bool) -> bool {
        self.incoming() == incoming && currency == "EUR" && (!own_transfer || self.is_saving())
    }

    /// The best fit of an amount booked on a day, and the answer to who is debited.
    fn amount(&self, amount: Money, day: Day) -> (i32, Option<Debit>) {
        let then = self.versions.iter().filter(|version| applies(version, day));
        let amounts = then.chain([&self.current]).flat_map(|version| expected_amounts(version));
        best_fit(amounts.map(|(expected, debit)| (closeness(apart(amount, expected)), debit)))
    }

    /// Also if the plan still has the amount before the last price change.
    fn amount_of(&self, stream: &Stream) -> (i32, Option<Debit>) {
        let amounts = [Some(stream.last_amount), Some(stream.usual_amount), stream.changed.map(|(before, _)| before)];
        best_fit(amounts.into_iter().flatten().map(|amount| self.amount(amount, stream.last)))
    }

    fn follows_rules(&self, booking: &Booking, searchable: &str) -> bool {
        self.rules.iter().any(|rule| match rule {
            PayeeRule::Iban(iban) => booking.iban.as_ref() == Some(iban),
            PayeeRule::Words(words) => contains_words(searchable, words.iter()),
        })
    }

    fn is_named(&self, searchable: &str) -> bool {
        !self.name.is_empty() && contains_words(searchable, self.name.iter())
    }

    /// If the names of two items are in a text, the longer one says more: "Car insurance" and not "Insurance".
    fn name_points(&self) -> i32 {
        self.name.len() as i32 * 4
    }

    /// The longest word that the name and the text share. It can be a part of a longer word in one of the two.
    fn shared_word<'b>(&'b self, searchable: &'b str) -> Option<&'b str> {
        shared_word(&self.name, searchable)
    }
}

fn shared_word<'b>(name: &'b [String], searchable: &'b str) -> Option<&'b str> {
    let long = |word: &&str| word.len() >= 5;
    let of_name = name.iter().map(String::as_str).filter(|word| word.len() >= 4);
    let shared = of_name.flat_map(|name| {
        let words = searchable.split(' ').filter(move |word| !word.is_empty());
        words.filter_map(move |word| match () {
            _ if word == name || (long(&name) && word.contains(name)) => Some(name),
            _ if long(&word) && name.contains(word) => Some(word),
            _ => None,
        })
    });
    shared.max_by_key(|word| word.len())
}

pub fn find(plan: &Plan) -> Found {
    let mut streams = streams(&plan.bookings, plan.today);
    end_moved_streams(plan, &mut streams);
    let mut search = SearchState {
        plan,
        last: streams.iter().map(|stream| stream.bookings[stream.bookings.len() - 1].1).collect(),
        seekers: families(&plan.items)
            .into_iter()
            .map(|versions| Seeker::new(plan, versions))
            // what somebody else pays is not among my bookings
            .filter(|seeker| seeker.current.paid_by.is_none() && seeker.current.amount > Money::ZERO)
            .collect(),
        in_stream: streams.iter().flat_map(|stream| stream.bookings.iter().map(|(_, index)| *index)).collect(),
        streams,
        known_until: BTreeMap::new(),
        matched: BTreeMap::new(),
        taken: HashSet::new(),
        texts: plan.bookings.iter().map(Booking::searchable).collect(),
    };
    if plan.bookings.is_empty() {
        return Found::default();
    }
    search.known_until = plan.bookings.iter().map(|booking| (booking.account_id, booking.day)).collect();
    search.by_payee();
    search.by_name();
    search.by_word();
    search.by_amount();
    search.by_successor();
    search.by_history();
    search.found()
}

/// Nothing more comes on a closed account, or where a payment goes on from another account. The bookings of the old account
/// alone do not show it, because there are no later ones.
fn end_moved_streams(plan: &Plan, streams: &mut [Stream]) {
    let payees: Vec<_> = streams.iter().map(|stream| payee_words(&stream.payee)).collect();
    let goes_on = |index: usize| {
        let before = &streams[index];
        streams.iter().enumerate().any(|(other, stream)| {
            stream.account_id != before.account_id
                && stream.first > before.last
                && (stream.incoming, stream.interval_months) == (before.incoming, before.interval_months)
                && stream.currency == before.currency
                && !payees[index].is_empty()
                && payees[other] == payees[index]
                && apart(stream.usual_amount, before.usual_amount) <= NEAR
        })
    };
    let is_closed = |stream: &Stream| plan.account(stream.account_id).is_some_and(|one| one.is_closed_on(plan.today));
    let ended: Vec<usize> = (0..streams.len()).filter(|index| is_closed(&streams[*index]) || goes_on(*index)).collect();
    for index in ended {
        (streams[index].status, streams[index].next) = (StreamStatus::Ended, None);
    }
}

struct SearchState<'a> {
    plan: &'a Plan,
    streams: Vec<Stream>,
    /// Position of the newest booking of each stream
    last: Vec<usize>,
    seekers: Vec<Seeker<'a>>,
    in_stream: HashSet<usize>,
    /// Last day with bookings of each account
    known_until: BTreeMap<i32, Day>,
    /// By position of the seeker
    matched: BTreeMap<usize, Match>,
    /// Streams that belong to an item
    taken: HashSet<usize>,
    /// What every booking can be found by. Worked out once, because every item looks at every booking.
    texts: Vec<String>,
}

impl SearchState<'_> {
    fn follows_rules(&self, seeker: &Seeker, position: usize) -> bool {
        seeker.follows_rules(&self.plan.bookings[position], &self.texts[position])
    }

    fn fit(&self, seeker: &Seeker, position: usize) -> i32 {
        let booking = &self.plan.bookings[position];
        seeker.amount(Money(booking.amount.0.abs()), booking.day).0
    }

    fn by_payee(&mut self) {
        let claims: Vec<usize> =
            (0..self.seekers.len()).filter(|index| !self.seekers[*index].rules.is_empty()).collect();
        if claims.is_empty() {
            return;
        }
        // a budget such as food collects everything from its payees, also what comes back every month
        let pairs = self.pairs(|seeker, stream, last| {
            let fit = seeker.amount_of(stream).0;
            (fit >= 1 && seeker.is_bill() && self.follows_rules(seeker, last)).then_some(fit)
        });
        self.assign(pairs, MatchedBy::Payee);

        let open = |search: &Self| -> Vec<usize> {
            claims.iter().copied().filter(|index| !search.matched.contains_key(index)).collect()
        };
        let of_payee = |search: &Self, index: usize| -> Vec<usize> {
            let seeker = &search.seekers[index];
            search.free_bookings(seeker).filter(|position| search.follows_rules(seeker, *position)).collect()
        };
        // one booking in the last interval is enough, because the plan knows the rhythm
        let mut pairs = Vec::new();
        for index in open(self).into_iter().filter(|index| self.seekers[*index].is_bill()) {
            let recent = self.in_last_interval(&self.seekers[index], &of_payee(self, index));
            let fits = recent.iter().map(|position| (index, *position, self.fit(&self.seekers[index], *position)));
            // a quite different amount only if there is nothing else
            pairs.extend(fits.filter(|(_, _, fit)| *fit >= 2 || (*fit == 1 && recent.len() == 1)));
        }
        for (index, position) in best_pairs(pairs) {
            self.single(index, position, MatchedBy::Payee);
        }
        let mut claimed: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for index in open(self) {
            of_payee(self, index).into_iter().for_each(|position| claimed.entry(position).or_default().push(index));
        }
        // the rest belongs to the item, but does not say when it is due
        for (position, seekers) in claimed {
            let [index] = seekers[..] else { continue };
            self.matched
                .entry(index)
                .or_insert_with(|| self.seekers[index].matched(MatchedBy::Payee))
                .bookings
                .push(position);
        }
    }

    fn by_name(&mut self) {
        let accounts: HashMap<i32, String> =
            self.plan.accounts.iter().map(|account| (account.id, searchable(&account.name))).collect();
        let pairs = self.pairs(|seeker, stream, last| {
            let to_pot = seeker.is_saving() && stream.other_account.is_some() && stream.other_account == seeker.account;
            let to_named =
                stream.other_account.and_then(|id| accounts.get(&id)).is_some_and(|name| seeker.is_named(name));
            let fit = seeker.amount_of(stream).0;
            let open = seeker.rules.is_empty() && fit >= 2;
            let named = to_pot || to_named || seeker.is_named(&self.texts[last]);
            (open && named).then_some(fit + seeker.name_points())
        });
        self.assign(pairs, MatchedBy::Name);

        let mut pairs = Vec::new();
        for (index, seeker) in self.seekers.iter().enumerate() {
            let long = seeker.current.interval_months >= 6 && seeker.is_bill() && seeker.rules.is_empty();
            if !long || self.matched.contains_key(&index) {
                continue;
            }
            let bookings: Vec<usize> = self.free_bookings(seeker).collect();
            let recent = self.in_last_interval(seeker, &bookings).into_iter();
            let named = recent.filter(|position| seeker.is_named(&self.texts[*position]));
            let fits = named.map(|position| (index, position, self.fit(seeker, position)));
            // the whole name is there, so the price may have changed a lot
            let fits = fits.filter(|(_, _, fit)| *fit >= 1);
            pairs.extend(fits.map(|(index, position, fit)| (index, position, fit + seeker.name_points())));
        }
        for (index, position) in best_pairs(pairs) {
            self.single(index, position, MatchedBy::Name);
        }
    }

    /// Items are often called "Internet" or "Dog insurance", and the bank names the company and somewhere one of the words.
    fn by_word(&mut self) {
        let searches = |seeker: &Seeker| seeker.rules.is_empty() && seeker.in_force && seeker.is_bill();
        let pairs = self.pairs(|seeker, stream, last| {
            let fit = seeker.amount_of(stream).0;
            let possible = searches(seeker) && !stream.has_ended() && fit >= 2;
            let text = &self.texts[last];
            let found = possible && seeker.shared_word(text).is_some();
            (found && !self.is_name_of_another(seeker, text, stream.last_amount, stream.last)).then_some(fit)
        });
        self.assign(pairs, MatchedBy::Word);

        // For a bill that was booked once there is no rhythm to compare. So the amount has to be the same, or the word has
        // to stand for this payee only, unlike "insurance".
        let mut pairs = Vec::new();
        for (index, seeker) in self.seekers.iter().enumerate() {
            if seeker.current.interval_months < 6 || !searches(seeker) || self.matched.contains_key(&index) {
                continue;
            }
            let bookings: Vec<usize> = self.free_bookings(seeker).collect();
            for position in self.in_last_interval(seeker, &bookings) {
                let booking = &self.plan.bookings[position];
                let fit = self.fit(seeker, position);
                let text = Some(&self.texts[position]).filter(|_| fit >= 2);
                let Some((text, word)) = text.and_then(|text| Some((text, seeker.shared_word(text)?))) else { continue };
                let says_enough = fit == 3 || self.is_of_one_payee(word, booking);
                let amount = Money(booking.amount.0.abs());
                if says_enough && !self.is_name_of_another(seeker, text, amount, booking.day) {
                    pairs.push((index, position, fit));
                }
            }
        }
        for (index, position) in best_pairs(pairs) {
            self.single(index, position, MatchedBy::Word);
        }
    }

    /// Nobody else I pay, or who pays me, has the word in a booking.
    fn is_of_one_payee(&self, word: &str, of: &Booking) -> bool {
        let payee = |booking: &Booking| payee_words(booking.counterparty.as_deref().unwrap_or_default());
        let (incoming, own) = (of.amount > Money::ZERO, payee(of));
        let mut with_word = self.plan.bookings.iter().zip(&self.texts).filter(|(_, text)| text.contains(word));
        !own.is_empty()
            && with_word.all(|(booking, _)| (booking.amount > Money::ZERO) != incoming || payee(booking) == own)
    }

    /// "Liability" in the text is the whole name of one item, so it is no sign for "Dog liability".
    fn is_name_of_another(&self, seeker: &Seeker, text: &str, amount: Money, day: Day) -> bool {
        let others = self.seekers.iter().enumerate().filter(|(index, other)| {
            let searches = other.rules.is_empty() && other.in_force && other.is_bill();
            other.current.id != seeker.current.id && searches && !self.matched.contains_key(index)
        });
        !seeker.is_named(text)
            && others.into_iter().any(|(_, other)| other.is_named(text) && other.amount(amount, day).0 >= 1)
    }

    /// The weakest evidence: only if nothing else fits either of the two.
    fn by_amount(&mut self) {
        let pairs = self.pairs(|seeker, stream, last| {
            let open = seeker.rules.is_empty() && seeker.in_force && seeker.is_bill() && !stream.has_ended();
            (open && seeker.amount_of(stream).0 == 3 && !self.is_of_another(seeker, last)).then_some(0)
        });
        let single = |pair: &&(usize, usize, i32)| {
            pairs.iter().filter(|other| other.0 == pair.0 || other.1 == pair.1).count() == 1
        };
        let single: Vec<_> = pairs.iter().filter(single).copied().collect();
        self.assign(single, MatchedBy::Amount);
    }

    /// A bill goes on with somebody else, for example after a change of the energy supplier. The first bookings of the new
    /// one show no rhythm yet, but the plan knows it.
    fn by_successor(&mut self) {
        for index in self.matched.keys().copied().collect::<Vec<_>>() {
            while let Some(before) = self.stopped(index) {
                if let Some(next) = self.next_stream(index, before) {
                    let (stream, debit) = (&self.streams[next], self.seekers[index].amount_of(&self.streams[next]).1);
                    let bookings = stream.bookings.iter().map(|(_, position)| *position);
                    let found = self.matched.get_mut(&index).expect("it is matched");
                    found.bookings.extend(bookings);
                    (found.stream, found.interval) = (Some(next), stream.interval_months);
                    (found.due_date, found.debit) = (Some(stream.due_date()), debit);
                    self.taken.insert(next);
                } else if let Some(later) = self.next_bookings(index, before) {
                    let (seeker, newest) = (&self.seekers[index], &self.plan.bookings[later[later.len() - 1]]);
                    let found = self.matched.get_mut(&index).expect("it is matched");
                    found.bookings.extend(later);
                    (found.stream, found.interval) = (None, seeker.current.interval_months);
                    found.due_date = Some(newest.day);
                    found.debit = seeker.amount(Money(newest.amount.0.abs()), newest.day).1;
                } else {
                    break;
                }
                // nothing more is expected from the one before
                (self.streams[before].status, self.streams[before].next) = (StreamStatus::Ended, None);
            }
        }
    }

    /// The stream of an item, if it has ended or its next payment should have come by now.
    fn stopped(&self, index: usize) -> Option<usize> {
        let position = self.matched[&index].stream.filter(|_| self.seekers[index].is_bill())?;
        let stream = &self.streams[position];
        let known = self.known_until.get(&stream.account_id).copied().unwrap_or(self.plan.today);
        let is_due = stream.expected().next().is_some_and(|next| next <= known);
        (stream.status != StreamStatus::Active || is_due).then_some(position)
    }

    /// Whether a payment to somebody else can stand for the next one of a stream: not if it came long before that one.
    fn replaces(&self, before: &Stream, day: Day) -> bool {
        before.status != StreamStatus::Active || before.expected().next().is_none_or(|next| day >= next.add_days(-LATE_DAYS))
    }

    /// The payee or the whole name show that a booking belongs to an item. If only the name does, the amount has to be
    /// similar.
    fn is_evident(&self, seeker: &Seeker, position: usize, fit: i32) -> bool {
        match seeker.rules.is_empty() {
            true => fit >= 2 && seeker.is_named(&self.texts[position]),
            false => fit >= 1 && self.follows_rules(seeker, position),
        }
    }

    /// The only stream that began after the one before.
    fn next_stream(&self, index: usize, before: usize) -> Option<usize> {
        let (seeker, before) = (&self.seekers[index], &self.streams[before]);
        let mut next = self.streams.iter().enumerate().filter(|(position, stream)| {
            !self.taken.contains(position)
                && !stream.has_ended()
                && stream.first > before.last
                && self.replaces(before, stream.last)
                && stream.interval_months == seeker.current.interval_months
                && seeker.can_be(stream.incoming, &stream.currency, stream.own_transfer)
                && self.is_evident(seeker, self.last[*position], seeker.amount_of(stream).0)
        });
        next.next().map(|(position, _)| position).filter(|_| next.next().is_none())
    }

    /// Bookings of somebody else after the last one of a stream, oldest first.
    fn next_bookings(&self, index: usize, before: usize) -> Option<Vec<usize>> {
        let (seeker, before) = (&self.seekers[index], &self.streams[before]);
        let payee = |booking: &Booking| payee_words(booking.counterparty.as_deref().unwrap_or_default());
        let new_rhythm = seeker.current.interval_months != before.interval_months;
        let goes_on = |position: &usize| {
            let booking = &self.plan.bookings[*position];
            let fit = self.fit(seeker, *position);
            // from the same payee it is rather a final bill, unless it is a new contract
            let days = (booking.day.0 - before.last.0).num_days();
            let is_near = apart(Money(booking.amount.0.abs()), before.last_amount) <= NEAR;
            let new_contract = (new_rhythm && fit >= 2) || (!seeker.rules.is_empty() && days >= BREAK_DAYS && is_near);
            days > 0
                && self.is_evident(seeker, *position, fit)
                && (new_contract || payee(booking) != payee_words(&before.payee))
        };
        let mut later: Vec<usize> = self.free_bookings(seeker).filter(goes_on).collect();
        let newest = *self.in_last_interval(seeker, &later).last()?;
        if !self.replaces(before, self.plan.bookings[newest].day) {
            return None;
        }
        let counterparty = |position: usize| &self.plan.bookings[position].counterparty;
        later.retain(|position| *position <= newest && counterparty(*position) == counterparty(newest));
        Some(later)
    }

    /// What belongs to an item as well, as its payee or its name show: earlier contracts, bills of earlier years, a final
    /// bill. It says nothing about the next one.
    fn by_history(&mut self) {
        let mut claims: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        let mut claimed_streams: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (index, found) in &self.matched {
            let seeker = &self.seekers[*index];
            let by_text = matches!(found.by, MatchedBy::Payee | MatchedBy::Name);
            if !found.regular || !by_text || !seeker.is_bill() {
                continue;
            }
            let first = found.bookings.first().map(|position| self.plan.bookings[*position].day);
            let belongs = |position: usize, fit: i32| match seeker.rules.is_empty() {
                true => fit >= 1 && seeker.is_named(&self.texts[position]),
                false => fit >= 1 && self.follows_rules(seeker, position),
            };
            let free = self.free_bookings(seeker);
            let free = free.filter(|position| belongs(*position, self.fit(seeker, *position)));
            free.for_each(|position| claims.entry(position).or_default().push(*index));
            for (position, stream) in self.streams.iter().enumerate() {
                let is_before = first.is_some_and(|first| stream.last < first) && !self.taken.contains(&position);
                let can_be = seeker.can_be(stream.incoming, &stream.currency, stream.own_transfer);
                if is_before && can_be && belongs(self.last[position], seeker.amount_of(stream).0) {
                    claimed_streams.entry(position).or_default().push(*index);
                }
            }
        }
        for (position, items) in claims {
            if let ([index], booking) = (&items[..], position) {
                self.matched.entry(*index).and_modify(|found| found.others.push(booking));
            }
        }
        for (position, items) in claimed_streams {
            let [index] = items[..] else { continue };
            let bookings: Vec<usize> = self.streams[position].bookings.iter().map(|(_, booking)| *booking).collect();
            self.taken.insert(position);
            self.matched.entry(index).and_modify(|found| found.others.extend(bookings));
        }
    }

    /// Items and streams without each other that have the same direction and rhythm, and how well they fit.
    fn pairs(&self, fit: impl Fn(&Seeker, &Stream, usize) -> Option<i32>) -> Vec<(usize, usize, i32)> {
        let mut pairs = Vec::new();
        for (index, seeker) in self.seekers.iter().enumerate().filter(|(index, _)| !self.matched.contains_key(index)) {
            for (position, stream) in self.streams.iter().enumerate() {
                let possible = !self.taken.contains(&position)
                    && seeker.can_be(stream.incoming, &stream.currency, stream.own_transfer)
                    && seeker.versions.iter().any(|version| version.interval_months == stream.interval_months);
                if let Some(fit) = possible.then(|| fit(seeker, stream, self.last[position])).flatten() {
                    // of two that fit equally well, one still comes and is on the account of the pot
                    let account = [Some(stream.account_id), stream.other_account].contains(&seeker.account);
                    let account = seeker.account.is_some() && account;
                    pairs.push((index, position, fit * 4 + i32::from(!stream.has_ended()) * 2 + i32::from(account)));
                }
            }
        }
        pairs
    }

    fn assign(&mut self, pairs: Vec<(usize, usize, i32)>, by: MatchedBy) {
        for (index, position) in best_pairs(pairs) {
            let stream = &self.streams[position];
            let found = Match {
                stream: Some(position),
                bookings: stream.bookings.iter().map(|(_, index)| *index).collect(),
                regular: true,
                interval: stream.interval_months,
                due_date: (!stream.has_ended()).then(|| stream.due_date()),
                debit: self.seekers[index].amount_of(stream).1,
                ..self.seekers[index].matched(by)
            };
            self.taken.insert(position);
            self.matched.insert(index, found);
        }
    }

    fn single(&mut self, index: usize, position: usize, by: MatchedBy) {
        let booking = &self.plan.bookings[position];
        let seeker = &self.seekers[index];
        let found = Match {
            bookings: vec![position],
            regular: true,
            due_date: Some(booking.day),
            debit: seeker.amount(Money(booking.amount.0.abs()), booking.day).1,
            ..seeker.matched(by)
        };
        self.matched.insert(index, found);
    }

    /// Bookings that belong to no stream and no item and could belong to this one.
    fn free_bookings<'b>(&'b self, seeker: &'b Seeker) -> impl Iterator<Item = usize> + 'b {
        let taken = self.matched_bookings();
        let all = self.plan.bookings.iter().enumerate().filter(|(_, booking)| booking.day <= self.plan.today);
        all.filter(move |(position, booking)| {
            seeker.can_be(booking.amount > Money::ZERO, &booking.currency, booking.own_transfer)
                && !taken.contains(position)
                && !(self.in_stream.contains(position) && seeker.is_bill())
        })
        .map(|(position, _)| position)
    }

    fn matched_bookings(&self) -> HashSet<usize> {
        self.matched.values().flat_map(|found| found.bookings.iter().chain(&found.others).copied()).collect()
    }

    /// Those that can be the last bill of an item, of bookings sorted by day. Of two that lie an interval apart, the later
    /// one is.
    fn in_last_interval(&self, seeker: &Seeker, bookings: &[usize]) -> Vec<usize> {
        let interval = seeker.current.interval_months.min(1200);
        let late = if interval >= 6 { LONG_INTERVAL_LATE_DAYS } else { LATE_DAYS };
        let day = |position: usize| self.plan.bookings[position].day;
        let start = |known: Day| known.add_months(-interval).add_days(-late);
        let starts: HashMap<i32, Day> = self.known_until.iter().map(|(id, known)| (*id, start(*known))).collect();
        let recent = bookings.iter().copied().filter(|position| {
            let booking = &self.plan.bookings[*position];
            starts.get(&booking.account_id).is_some_and(|start| booking.day > *start)
        });
        let recent: Vec<usize> = recent.collect();
        let is_followed = |position: &usize| {
            let booking = &self.plan.bookings[*position];
            let next = booking.day.add_months(interval);
            let (from, to) = (next.add_days(-LATE_DAYS), next.add_days(late));
            let in_time = recent.partition_point(|later| day(*later) < from);
            let in_time = recent[in_time..].iter().take_while(|later| day(**later) <= to);
            in_time.map(|later| &self.plan.bookings[*later]).any(|later| {
                let is_similar = apart(Money(later.amount.0.abs()), Money(booking.amount.0.abs())) <= FAR;
                is_similar && later.counterparty == booking.counterparty
            })
        };
        recent.iter().copied().filter(|position| !is_followed(position)).collect()
    }

    /// When the others paid their part of each split bill the last time. Their transfers name the item or who it is paid to,
    /// and have the amount of their part, or for a bill every few months of a monthly share of it.
    fn repaid(&self) -> HashMap<i32, Repaid> {
        let split = self.seekers.iter().enumerate().filter(|(_, seeker)| seeker.current.split_by > 1.0);
        split
            .filter_map(|(index, seeker)| Some((seeker, self.repaid_for(seeker, self.matched.get(&index))?)))
            .flat_map(|(seeker, repaid)| seeker.versions.iter().map(move |version| (version.id, repaid)))
            .collect()
    }

    fn repaid_for(&self, seeker: &Seeker, found: Option<&Match>) -> Option<Repaid> {
        let item = seeker.current;
        let by_bookings = found.filter(|found| found.interval == item.interval_months).and_then(|found| found.due_date);
        let due = item.due_date.or(by_bookings)?;
        let others = item.amount.cents() - item.amount.cents() / item.split_by;
        let monthly = (2..=12).contains(&item.interval_months).then(|| others / f64::from(item.interval_months));
        let parts = [Some((others, false)), monthly.map(|part| (part, true))];

        let payee = |booking: &Booking| payee_words(booking.counterparty.as_deref().unwrap_or_default());
        let payees: HashSet<_> = found.iter().flat_map(|found| &found.bookings).collect();
        let payees: HashSet<_> = payees.into_iter().map(|position| payee(&self.plan.bookings[*position])).collect();
        let since = self.plan.today.add_months(-item.interval_months).add_days(-REPAID_DAYS);
        let recent = self.plan.bookings.iter().enumerate().rev();
        let recent = recent.skip_while(|(_, booking)| booking.day > self.plan.today);
        let mut theirs = recent.take_while(|(_, booking)| booking.day >= since).filter(|(position, booking)| {
            let from_others = booking.amount > Money::ZERO && booking.in_euros() && !booking.own_transfer;
            let text = &self.texts[*position];
            let names_it = || seeker.shared_word(text).is_some() || payees.iter().any(|name| shared_word(name, text).is_some());
            // what the payee of the bill sends is a refund
            from_others && !payees.contains(&payee(booking)) && names_it()
        });
        let (day, every_month) = theirs.find_map(|(_, booking)| {
            let of_part = |(part, _): &(f64, bool)| apart(booking.amount, Money::from_cents(*part));
            let fitting = parts.into_iter().flatten().filter(|part| of_part(part) <= NEAR);
            fitting.min_by(|a, b| of_part(a).total_cmp(&of_part(b))).map(|(_, every_month)| (booking.day, every_month))
        })?;
        let interval_months = if every_month { 1 } else { item.interval_months };
        let bills = BudgetItem { due_date: Some(due), interval_months, valid_from: None, valid_to: None, ..item.data.clone() };
        let bill = due_dates(&bills, day.add_months(-interval_months)).take_while(|due| *due <= day).last()?;
        Some(Repaid { days_after: (day.0 - bill.0).num_days().try_into().ok()?, every_month })
    }

    /// Only the amount fits, and the text names another item, so there is no reason to ask about this one.
    fn is_of_another(&self, seeker: &Seeker, position: usize) -> bool {
        let text = &self.texts[position];
        seeker.shared_word(text).is_none()
            && !self.follows_rules(seeker, position)
            && self.seekers.iter().any(|other| {
                other.current.id != seeker.current.id && other.in_force && other.is_named(text) && self.fit(other, position) >= 1
            })
    }

    fn found(self) -> Found {
        let open = self.open_items();
        let repaid = self.repaid();
        let matches: Vec<Match> = self.matched.into_values().collect();
        let by_item = matches.iter().enumerate().flat_map(|(at, found)| found.items.iter().map(move |id| (*id, at)));
        let by_position: HashMap<usize, usize> = matches
            .iter()
            .enumerate()
            .flat_map(|(at, found)| found.bookings.iter().chain(&found.others).map(move |position| (*position, at)))
            .collect();
        // also one of many payments to the payees of an item
        let of_stream = |stream: &Stream| by_position.get(&stream.bookings[stream.bookings.len() - 1].1).copied();
        let by_stream = self.streams.iter().enumerate().filter_map(|(index, stream)| Some((index, of_stream(stream)?)));
        let by_booking = by_position.iter().map(|(position, at)| (self.plan.bookings[*position].id, *at));
        Found {
            by_item: by_item.collect(),
            by_booking: by_booking.collect(),
            by_stream: by_stream.collect(),
            streams: self.streams,
            open,
            matches,
            repaid,
        }
    }

    // --- what stays open ---

    fn open_items(&self) -> Vec<OpenItem> {
        let bookings = LazyCell::new(|| {
            let matched = self.matched_bookings();
            let free = (0..self.plan.bookings.len())
                .filter(|position| !matched.contains(position) && !self.in_stream.contains(position));
            free.collect::<Vec<usize>>()
        });
        let open = self.seekers.iter().enumerate().filter(|(index, seeker)| {
            let without_date = self.matched.get(index).is_none_or(|found| !found.regular);
            seeker.in_force && without_date && (seeker.is_bill() || !seeker.rules.is_empty())
        });
        // a budget such as food for a month has bookings, but no due date
        let open = open.filter(|(index, seeker)| seeker.is_bill() || !self.matched.contains_key(index));
        open.map(|(index, seeker)| {
            let mut candidates: Vec<(i32, Candidate)> = self
                .streams
                .iter()
                .enumerate()
                .filter_map(|(position, stream)| {
                    let free = !self.taken.contains(&position) && !stream.has_ended();
                    free.then(|| self.stream_candidate(seeker, position)).flatten()
                })
                .collect();
            if seeker.current.interval_months >= 6 {
                let recent = self.in_last_interval(seeker, &bookings);
                candidates.extend(recent.into_iter().filter_map(|position| self.booking_candidate(seeker, position)));
            }
            candidates.sort_by_key(|(points, candidate)| std::cmp::Reverse((*points, candidate.last)));
            let problem = match (seeker.rules.is_empty(), candidates.len()) {
                (false, _) if self.matched.contains_key(&index) => "its transactions do not show when it is due",
                (false, 0) => "no transaction fits the payee",
                (false, _) => "the payee alone does not tell which payment it is",
                (true, 0) => "no transaction fits",
                (true, 1) => "one payment could be it",
                (true, _) => "several payments could be it",
            };
            OpenItem {
                id: seeker.current.id,
                name: seeker.current.name.clone(),
                amount: seeker.current.amount,
                interval_months: seeker.current.interval_months,
                problem: problem.to_string(),
                candidates: candidates.into_iter().take(MAX_CANDIDATES).map(|(_, candidate)| candidate).collect(),
            }
        })
        .collect()
    }

    /// With points for how good it is.
    fn stream_candidate(&self, seeker: &Seeker, position: usize) -> Option<(i32, Candidate)> {
        let (stream, last) = (&self.streams[position], self.last[position]);
        if self.is_of_another(seeker, last) {
            return None;
        }
        let last_text = &self.texts[last];
        let last = &self.plan.bookings[last];
        let (points, reason) = possible(seeker, stream, last, last_text)?;
        Some((
            points,
            Candidate {
                payee: stream.payee.clone(),
                account: self.account_name(stream.account_id),
                amount: stream.last_amount,
                interval_months: Some(stream.interval_months),
                last: stream.last,
                reason,
                transactions: stream.bookings.iter().rev().take(3).map(|(_, at)| self.plan.bookings[*at].id).collect(),
            },
        ))
    }

    fn booking_candidate(&self, seeker: &Seeker, position: usize) -> Option<(i32, Candidate)> {
        let booking = &self.plan.bookings[position];
        let amount = Money(booking.amount.0.abs());
        let fits = seeker.can_be(booking.amount > Money::ZERO, &booking.currency, booking.own_transfer);
        let fit = seeker.amount(amount, booking.day).0;
        if !fits || fit < 2 || booking.day > self.plan.today {
            return None;
        }
        let word = seeker.shared_word(&self.texts[position]);
        // the amount alone says little, and nothing at all on an account that does not pay these bills
        let other_account = seeker.account.is_some_and(|account| account != booking.account_id);
        if word.is_none() && (fit < 3 || other_account || self.is_of_another(seeker, position)) {
            return None;
        }
        let amounts = if fit == 3 { "same amount" } else { "similar amount" };
        let word_found = word.map(|word| format!(", '{word}' in the text"));
        let points = fit * 2 + if word_found.is_some() { 4 } else { 0 };
        Some((
            points,
            Candidate {
                payee: shown_name(booking),
                account: self.account_name(booking.account_id),
                amount,
                interval_months: None,
                last: booking.day,
                reason: format!("{amounts}, booked once{}", word_found.unwrap_or_default()),
                transactions: vec![booking.id],
            },
        ))
    }

    fn account_name(&self, id: i32) -> String {
        self.plan.account(id).map(|account| account.name.clone()).unwrap_or_default()
    }
}

/// Two belong together if each is the only best one for the other.
fn best_pairs(mut pairs: Vec<(usize, usize, i32)>) -> Vec<(usize, usize)> {
    let mut best = Vec::new();
    loop {
        let only_best = |pair: &(usize, usize, i32)| {
            let others = pairs.iter().filter(|other| (other.0 == pair.0) != (other.1 == pair.1));
            others.into_iter().all(|other| other.2 < pair.2)
        };
        let Some((index, position, _)) = pairs.iter().copied().find(only_best) else { return best };
        pairs.retain(|other| other.0 != index && other.1 != position);
        best.push((index, position));
    }
}

impl Seeker<'_> {
    /// A match without anything found yet.
    fn matched(&self, by: MatchedBy) -> Match {
        Match {
            items: self.versions.iter().map(|version| version.id).collect(),
            by,
            stream: None,
            bookings: Vec::new(),
            others: Vec::new(),
            regular: false,
            interval: self.current.interval_months,
            due_date: None,
            debit: None,
        }
    }
}

/// Why a stream could belong to an item, if it could, with points for how likely it is.
fn possible(seeker: &Seeker, stream: &Stream, last: &Booking, text: &str) -> Option<(i32, String)> {
    if !seeker.can_be(stream.incoming, &stream.currency, stream.own_transfer) {
        return None;
    }
    let same_rhythm = seeker.current.interval_months == stream.interval_months;
    let word = seeker.shared_word(text);
    let by_rule = seeker.follows_rules(last, text);
    let fit = seeker.amount_of(stream).0;
    let (days_apart, _) = expected_amounts(seeker.current)
        .into_iter()
        .map(|(amount, _)| {
            let planned = amount.cents() / f64::from(seeker.current.interval_months);
            (planned.max(stream.monthly()) / planned.min(stream.monthly()).max(1.0), ())
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))?;
    let same_per_month = !same_rhythm && days_apart < 1.01;
    // about the same amount says something on the account that pays the item, and nothing elsewhere
    let its_account = [Some(stream.account_id), stream.other_account].contains(&seeker.account);
    let similar = fit == 2 && same_rhythm && (seeker.account.is_none() || its_account);
    let likely = by_rule || fit == 3 || same_per_month || similar || (word.is_some() && fit >= 1);
    if !likely {
        return None;
    }
    let mut reasons = Vec::new();
    if by_rule {
        reasons.push("fits the payee".to_string());
    }
    if let Some(word) = &word {
        reasons.push(format!("'{word}' in the text"));
    }
    reasons.push(match fit {
        _ if same_per_month => "the same per month".to_string(),
        3 => "same amount".to_string(),
        2 => "similar amount".to_string(),
        _ => "another amount".to_string(),
    });
    reasons.push(if same_rhythm {
        "same rhythm".to_string()
    } else {
        format!("but every {} months instead of {}", stream.interval_months, seeker.current.interval_months)
    });
    let points = i32::from(by_rule) * 8
        + i32::from(word.is_some()) * 4
        + if same_per_month { 4 } else { fit * 2 }
        + i32::from(same_rhythm) * 3;
    Some((points, reasons.join(", ")))
}

/// Items without bookings that a stream could belong to.
pub fn possible_items(plan: &Plan, stream: &Stream) -> Vec<PossibleItem> {
    let last = &plan.bookings[stream.bookings[stream.bookings.len() - 1].1];
    let text = last.searchable();
    let open: HashSet<i32> = plan.found().open.iter().map(|item| item.id).collect();
    let mut items: Vec<(i32, PossibleItem)> = families(&plan.items)
        .into_iter()
        .filter(|versions| versions.iter().any(|version| open.contains(&version.id)))
        .map(|versions| Seeker::new(plan, versions))
        .filter_map(|seeker| {
            let (points, reason) = possible(&seeker, stream, last, &text)?;
            Some((points, PossibleItem { id: seeker.current.id, name: seeker.current.name.clone(), reason }))
        })
        .collect();
    items.sort_by_key(|(points, _)| std::cmp::Reverse(*points));
    items.into_iter().take(MAX_CANDIDATES).map(|(_, item)| item).collect()
}

// --- the tool ----------------------------------------------------------------------------------------------------------

pub fn recurring_payments(plan: &Plan, input: RecurringInput) -> Result<RecurringView, String> {
    let account = input.account.as_ref().map(|account| plan.account_called(account)).transpose()?;
    let search = input.search.as_deref().map(str::trim).filter(|search| !search.is_empty());
    let search = search.map(|search| match words(search).join(" ") {
        words if words.is_empty() => Err(format!("search needs at least one letter or digit, '{search}' has none")),
        words => Ok(words),
    });
    let search = search.transpose()?;
    let streams = plan.found().streams.iter().enumerate().filter(|(_, stream)| {
        let incoming = input.direction.map(|direction| direction == Direction::In);
        account.is_none_or(|account| account.id == stream.account_id)
            && incoming.is_none_or(|incoming| incoming == stream.incoming)
            && (input.include_ended || !stream.has_ended())
    });
    let of_loan = |name: &str| plan.account_named(name).is_some_and(|account| account.kind == AccountKind::Loan);
    let lacks_item = |payment: &RecurringPayment| {
        payment.budget_item.is_none() && !payment.own_transfer && !of_loan(&payment.account)
    };
    let payments: Vec<RecurringPayment> = streams
        .map(|(index, stream)| recurring_payment(plan, index, stream))
        .filter(|payment| !input.not_in_plan || lacks_item(payment))
        .filter(|payment| {
            let item = payment.budget_item.as_ref().map_or("", |item| &item.name);
            let text = searchable(&format!("{} {item}", payment.payee));
            search.as_ref().is_none_or(|search| text.contains(search))
        })
        .collect();

    // the money of a joint account is not mine alone
    let shared = |name: &str| plan.account_named(name).is_some_and(|account| account.shared);
    let per_month = |direction: Direction| {
        let counted = payments.iter().filter(|payment| payment.direction == direction && payment.currency == "EUR");
        let counted = counted.filter(|payment| account.is_some() || !shared(&payment.account));
        let counted = counted.filter(|payment| !payment.own_transfer && payment.status != StreamStatus::Ended);
        let cents = counted.map(|payment| payment.usual_amount.cents() / f64::from(payment.interval_months));
        Money::from_cents(cents.sum())
    };
    Ok(RecurringView {
        out_per_month: per_month(Direction::Out),
        in_per_month: per_month(Direction::In),
        payments,
        items_without_transactions: plan.found().open.clone(),
        known_days: super::bookings::known_days(plan, account.map(|account| account.id)),
    })
}

fn recurring_payment(plan: &Plan, index: usize, stream: &Stream) -> RecurringPayment {
    let name = |id: i32| plan.account(id).map(|account| account.name.clone());
    let item = plan.found().item_of_stream(index);
    let possible_items = if item.is_none() && !stream.has_ended() { possible_items(plan, stream) } else { Vec::new() };
    RecurringPayment {
        payee: stream.payee.clone(),
        account: name(stream.account_id).unwrap_or_default(),
        direction: if stream.incoming { Direction::In } else { Direction::Out },
        interval_months: stream.interval_months,
        day: stream.day,
        currency: stream.currency.clone(),
        amount: stream.last_amount,
        varies: stream.varies,
        usual_amount: stream.usual_amount,
        amount_before: stream.changed.map(|(amount, _)| amount),
        changed_on: stream.changed.map(|(_, day)| day),
        per_month: Money::from_cents(stream.monthly()),
        per_year: Money::from_cents(stream.monthly() * 12.0),
        first: stream.first,
        last: stream.last,
        count: stream.bookings.len() as i32,
        status: stream.status,
        next_expected: stream.next,
        missing_since: stream.missing_since,
        own_transfer: stream.own_transfer,
        other_account: stream.other_account.and_then(name),
        budget_item: item
            .and_then(|(id, matched_by)| Some(BudgetItemMatch { id, name: plan.item(id)?.name.clone(), matched_by })),
        possible_items,
        transactions: stream.bookings.iter().rev().take(24).map(|(_, at)| plan.bookings[*at].id).collect(),
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::json;

    use super::{
        super::{
            budget::budget,
            reserve::{
                reserve_target,
                upcoming_payments,
            },
            store,
            tools,
        },
        *,
    };

    const IBAN: &str = "DE09000000000000000001";

    fn day(text: &str) -> Day {
        text.parse().unwrap()
    }

    fn euros(euros: f64) -> Money {
        Money::from_euros(euros)
    }

    fn cost(name: &str, amount: f64, interval_months: i32) -> BudgetItem {
        BudgetItem {
            name: name.to_string(),
            cost_type: Some(CostType::Fixed),
            amount: euros(amount),
            interval_months,
            ..Default::default()
        }
    }

    /// Day, euros, counterparty, text.
    type Short<'a> = (&'a str, f64, &'a str, &'a str);

    fn monthly<'a>(months: &'a [&'a str], euros: f64, payee: &'a str, text: &'a str) -> Vec<Short<'a>> {
        months.iter().map(|date| (*date, euros, payee, text)).collect()
    }

    const TENTH: [&str; 5] = ["2026-08-10", "2026-09-10", "2026-10-12", "2026-11-10", "2026-12-10"];

    /// On 15 December 2026 with the accounts Main (1) and Pot (2), on which the pot "Holiday" lies.
    fn plan(items: impl IntoIterator<Item = BudgetItem>, bookings: &[Short]) -> Plan {
        let account = |name: &str| Account { name: name.to_string(), ..Default::default() };
        let mut plan = Plan {
            today: day("2026-12-15"),
            items: (1..).zip(items).map(Row::from).collect(),
            accounts: vec![Row { id: 1, data: account("Main") }, Row { id: 2, data: account("Pot account") }],
            pots: vec![Row {
                id: 1,
                data: Pot {
                    name: "Holiday".to_string(),
                    account: Some("Pot account".to_string()),
                    ..Default::default()
                },
            }],
            bookings: (1..)
                .zip(bookings)
                .map(|(id, (date, amount, counterparty, text))| Booking {
                    id,
                    account_id: 1,
                    day: day(date),
                    amount: euros(*amount),
                    currency: "EUR".to_string(),
                    counterparty: Some(counterparty.to_string()).filter(|name| !name.is_empty()),
                    text: text.to_string(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        plan.bookings.sort_by_key(|booking| booking.day);
        plan.found = Default::default();
        plan
    }

    fn of(plan: &Plan, id: i32) -> Option<Booked> {
        booked(plan, plan.item(id).unwrap())
    }

    // --- where a payment ends ---

    #[test]
    fn a_payment_that_goes_on_from_another_account_has_ended_on_the_old_one() {
        let months = ["2026-05-11", "2026-06-10", "2026-07-10", "2026-08-10", "2026-09-10", "2026-10-12", "2026-11-10"];
        let mut plan = plan([cost("Dog tax", 30.0, 1)], &monthly(&months, -30.0, "Musterstadt", "Ref 1"));
        plan.bookings[..3].iter_mut().for_each(|booking| booking.account_id = 2);
        let found = of(&plan, 1).expect("the payments on the new account belong to the item");
        assert_eq!((found.account.as_str(), found.last), ("Main", day("2026-11-10")));
        let ended: Vec<_> = plan.found().streams.iter().map(|one| (one.account_id, one.has_ended(), one.next)).collect();
        assert!(ended.contains(&(2, true, None)), "{ended:?}");
    }

    #[rstest]
    #[case::closed("2026-09-30", 0.0, true)]
    #[case::just_empty("2026-12-10", 0.0, false)]
    #[case::not_empty("2026-09-30", 5.0, false)]
    fn nothing_more_comes_on_a_closed_account(#[case] date: &str, #[case] balance: f64, #[case] ended: bool) {
        let months = ["2026-06-10", "2026-07-10", "2026-08-10", "2026-09-10"];
        let mut plan = plan([], &monthly(&months, -5.0, "Musterbank", "Account fee"));
        plan.accounts[0].data.balances = vec![Balance { date: day(date), amount: euros(balance), source: String::new() }];
        let stream = &plan.found().streams[0];
        assert_eq!((stream.has_ended(), stream.next.is_none()), (ended, ended));
        assert_eq!(not_in_plan(&plan).count(), usize::from(!ended));
    }

    // --- evidence ---

    #[rstest]
    #[case::counterparty("Strom", None, "STROM NORD GMBH", "Abschlag", Some(MatchedBy::Name))]
    #[case::text("Internet", None, "Nordnetz AG", "Ihr INTERNET Vertrag 12", Some(MatchedBy::Name))]
    #[case::umlaut("Müllabfuhr", None, "Muellabfuhr Musterstadt", "", Some(MatchedBy::Name))]
    #[case::payee("Strom", Some("Nordnetz"), "Nordnetz AG", "Abschlag", Some(MatchedBy::Payee))]
    #[case::payee_in_text(
        "Strom",
        Some("Vertrag 4711"),
        "Nordnetz AG",
        "Abschlag Vertrag 4711",
        Some(MatchedBy::Payee)
    )]
    #[case::alternative("Strom", Some("Altstrom; Nordnetz"), "Nordnetz AG", "", Some(MatchedBy::Payee))]
    // the amount and the rhythm are the same, and there is nothing else
    #[case::amount("Strom", None, "Nordnetz AG", "Abschlag", Some(MatchedBy::Amount))]
    // a payee that was set is the only evidence that counts
    #[case::other_payee("Strom", Some("Stadtwerke"), "Strom Nord", "Abschlag", None)]
    fn finds_bookings(
        #[case] name: &str,
        #[case] payee: Option<&str>,
        #[case] counterparty: &str,
        #[case] text: &str,
        #[case] expected: Option<MatchedBy>,
    ) {
        let item = BudgetItem { payee: payee.map(str::to_string), ..cost(name, 60.0, 1) };
        let plan = plan([item], &monthly(&TENTH, -60.0, counterparty, text));
        let found = of(&plan, 1);
        assert_eq!(found.as_ref().map(|found| found.matched_by), expected);
        if let Some(found) = found {
            assert_eq!((found.last, found.amount, found.planned_amount), (day("2026-12-10"), euros(60.0), None));
            assert_eq!(found.due_date.map(|due| due.to_string()[8..].to_string()), Some("10".to_string()));
        }
    }

    #[test]
    fn a_payee_can_be_an_iban() {
        let item = BudgetItem { payee: Some("DE09 0000 0000 0000 0000 01".to_string()), ..cost("Strom", 99.0, 1) };
        let mut plan = plan([item], &monthly(&TENTH, -60.0, "Nordnetz", ""));
        plan.bookings.iter_mut().for_each(|booking| booking.iban = Some(IBAN.to_string()));
        plan.found = Default::default();
        assert_eq!(of(&plan, 1).unwrap().planned_amount, Some(euros(99.0)));
    }

    #[test]
    fn what_is_ambiguous_stays_open_with_candidates() {
        let mut bookings = monthly(&TENTH, -15.0, "Nordnetz", "Vertrag A");
        bookings.extend(monthly(&TENTH, -15.0, "Tonwelle", "Abo"));
        // two payments for one item
        let one = plan([cost("Musik", 15.0, 1)], &bookings);
        assert_eq!(of(&one, 1), None);
        let open = &one.found().open[0];
        assert_eq!((open.candidates.len(), open.problem.as_str()), (2, "several payments could be it"));
        assert_eq!(open.candidates[0].reason, "same amount, same rhythm");
        // two items for one payment
        let two = plan([cost("Musik", 15.0, 1), cost("Internet", 15.0, 1)], &bookings[..5]);
        assert_eq!(two.found().open.len(), 2);
        let items = possible_items(&two, &two.found().streams[0]);
        assert_eq!(items.iter().map(|item| item.name.as_str()).collect::<Vec<_>>(), ["Musik", "Internet"]);
        // the name of one decides, and then the other one is clear too
        let three = plan([cost("Tonwelle", 15.0, 1), cost("Internet", 15.0, 1)], &bookings);
        assert_eq!(of(&three, 1).unwrap().matched_by, MatchedBy::Name);
        assert_eq!(of(&three, 2).unwrap().payee, "Nordnetz");
    }

    /// The same amount alone is no reason to ask.
    #[rstest]
    #[case::bills_account("Nordnetz", 1, &["2026-11-25"], 1)]
    #[case::another_account("City trains", 2, &["2026-11-25"], 0)]
    #[case::every_year("Nordnetz", 1, &["2024-11-20", "2025-11-20", "2026-11-25"], 1)]
    #[case::every_year_elsewhere("City restaurant", 2, &["2024-11-20", "2025-11-20", "2026-11-25"], 0)]
    // the text names another item, whose amount has changed
    #[case::of_another_item("Nordschutz Liability", 1, &["2024-11-20", "2025-11-20", "2026-11-25"], 0)]
    fn far_fetched_payments_are_no_candidates(
        #[case] payee: &str,
        #[case] account: i32,
        #[case] days: &[&str],
        #[case] expected: usize,
    ) {
        let in_pot = |item: BudgetItem| BudgetItem { pot: Some("Bills".to_string()), ..item };
        let items = [in_pot(cost("Garage costs", 65.0, 12)), in_pot(cost("Liability", 45.0, 12))];
        let amount = if days.len() > 1 { -68.0 } else { -65.0 };
        let mut plan = plan(items, &monthly(days, amount, payee, ""));
        plan.bookings.iter_mut().for_each(|one| one.account_id = account);
        plan.settings.reserve_account = Some("Main".to_string());
        plan.settings.reserve_pots = vec!["Bills".to_string()];
        plan.found = Default::default();
        let open = plan.found().open.iter().find(|item| item.name == "Garage costs").unwrap();
        assert_eq!(open.candidates.len(), expected, "{open:?}");
    }

    #[rstest]
    #[case::only_the_amount("Nordnetz", true)]
    #[case::of_another_item("Nordschutz Liability", false)]
    fn the_same_amount_is_no_evidence_if_the_text_names_another_item(#[case] payee: &str, #[case] expected: bool) {
        let items = [cost("Garage costs", 65.0, 1), cost("Liability", 45.0, 1)];
        assert_eq!(of(&plan(items, &monthly(&TENTH, -65.0, payee, "")), 1).is_some(), expected);
    }

    #[test]
    fn two_contracts_of_one_payee_are_told_apart_by_the_amount() {
        let mut bookings = monthly(&TENTH, -12.5, "Nordschutz", "Beitrag");
        bookings.extend(monthly(&TENTH, -31.0, "Nordschutz", "Beitrag"));
        let payee = |item: BudgetItem| BudgetItem { payee: Some("Nordschutz".to_string()), ..item };
        let plan = plan([payee(cost("Liability", 31.0, 1)), payee(cost("Legal", 12.5, 1))], &bookings);
        assert_eq!([1, 2].map(|id| of(&plan, id).unwrap().amount), [euros(31.0), euros(12.5)]);
    }

    /// The plan knows the rhythm, so a single booking tells the day.
    #[rstest]
    #[case::name("Liability insurance", None, -62.4, Some("2026-03-02"))]
    #[case::name_and_new_price("Liability insurance", None, -65.1, Some("2026-03-02"))]
    #[case::name_and_much_higher_price("Liability insurance", None, -95.0, Some("2026-03-02"))]
    #[case::name_and_other_amount("Liability insurance", None, -162.4, None)]
    #[case::payee("Haftpflicht", Some("Nordschutz"), -62.4, Some("2026-03-02"))]
    // the amount alone could be anything, so it is only a candidate
    #[case::amount("Haftpflicht", None, -62.4, None)]
    fn a_yearly_item_needs_one_booking(
        #[case] name: &str,
        #[case] payee: Option<&str>,
        #[case] amount: f64,
        #[case] due: Option<&str>,
    ) {
        let item = BudgetItem { payee: payee.map(str::to_string), ..cost(name, 62.4, 12) };
        let bookings =
            [("2026-03-02", amount, "Nordschutz AG", "LIABILITY INSURANCE 2026"), ("2026-12-10", -5.0, "Bakery", "")];
        let plan = plan([item], &bookings);
        assert_eq!(of(&plan, 1).and_then(|found| found.due_date), due.map(day));
        if due.is_none() && amount == -62.4 {
            assert_eq!(plan.found().open[0].candidates[0].reason, "same amount, booked once");
        }
        let line = &budget(&plan, plan.today.month()).expenses[0].lines[0];
        assert_eq!(line.next_due, due.map(|_| day("2027-03-02")));
        // what is entered stays as it is
        assert_eq!(line.item.due_date, None);
    }

    /// The bank names the company, and one word is in the text or a part of a word there.
    #[rstest]
    #[case::whole_word("Festnetz Internet", 1, -39.9, "Ihr Festnetz Vertrag", Some(MatchedBy::Word))]
    #[case::part_of_the_text("Dog insurance", 1, -39.9, "Petinsurance 12/26", Some(MatchedBy::Word))]
    #[case::part_of_the_name("Hundekrankenversicherung", 1, -39.9, "Krankenversicherung", Some(MatchedBy::Word))]
    #[case::other_amount("Festnetz Internet", 1, -139.9, "Ihr Festnetz Vertrag", None)]
    #[case::other_rhythm("Festnetz Internet", 2, -39.9, "Ihr Festnetz Vertrag", None)]
    #[case::short_part("Car tax", 1, -39.9, "Taxi", None)]
    fn one_word_is_enough_if_the_rest_fits(
        #[case] name: &str,
        #[case] interval: i32,
        #[case] amount: f64,
        #[case] text: &str,
        #[case] expected: Option<MatchedBy>,
    ) {
        let plan = plan([cost(name, 42.0, interval)], &monthly(&TENTH, amount, "Nordnetz AG", text));
        assert_eq!(of(&plan, 1).map(|found| found.matched_by), expected);
    }

    /// The new supplier was booked once, and its bookings show no rhythm yet.
    #[rstest]
    #[case::name(None, "STROM Abschlag", Some("2026-12-04"))]
    #[case::payee(Some("Nordnetz; Seaguard"), "Abschlag", Some("2026-12-04"))]
    #[case::something_else(None, "Abschlag", None)]
    fn another_supplier_takes_over(#[case] payee: Option<&str>, #[case] text: &str, #[case] due: Option<&str>) {
        let months = ["2026-04-10", "2026-05-11", "2026-06-10", "2026-07-10", "2026-08-10"];
        let mut bookings = monthly(&months, -60.0, "Nordnetz AG", "Strom");
        bookings.push(("2026-12-04", -55.0, "Seaguard SE", text));
        let item = BudgetItem { payee: payee.map(str::to_string), ..cost("Strom", 60.0, 1) };
        let plan = plan([item], &bookings);
        let found = of(&plan, 1).unwrap();
        assert_eq!((found.due_date, found.ended), (due.map(day), due.is_none()));
        // the payments before still belong to the item
        assert_eq!(plan.found().item_of_stream(0).unwrap().0, 1);
        if due.is_some() {
            assert_eq!((found.payee.as_str(), found.transactions.len()), ("Seaguard SE", 6));
            assert_eq!((found.amount, found.planned_amount), (euros(55.0), Some(euros(60.0))));
        }
    }

    /// The same payee again: a new contract if its payee is set, and maybe a final bill if not.
    #[rstest]
    #[case::payee(Some("Sportwerk"), Some("2026-12-04"))]
    #[case::name(None, None)]
    fn a_contract_starts_again_after_a_break(#[case] payee: Option<&str>, #[case] due: Option<&str>) {
        let months = ["2026-02-02", "2026-03-02", "2026-04-01", "2026-05-04", "2026-06-01"];
        let mut bookings = monthly(&months, -25.0, "Sportwerk GmbH", "");
        bookings.push(("2026-12-04", -28.0, "Sportwerk GmbH", ""));
        let item = BudgetItem { payee: payee.map(str::to_string), ..cost("Sportwerk", 25.0, 1) };
        assert_eq!(of(&plan([item], &bookings), 1).unwrap().due_date, due.map(day));
    }

    /// The new supplier was paid once, or often enough for a rhythm of its own. The plan still has the old price.
    #[rstest]
    #[case::old_one_only_late(&["2026-12-10"], None)]
    #[case::rhythm(&["2026-10-12", "2026-11-10", "2026-12-10"], None)]
    #[case::payee(&["2026-10-12", "2026-11-10", "2026-12-10"], Some("Nordnetz; Seaguard"))]
    fn nothing_is_expected_from_the_supplier_before(#[case] new: &[&str], #[case] payee: Option<&str>) {
        let old = ["2026-05-11", "2026-06-10", "2026-07-10", "2026-08-10", "2026-09-10", "2026-10-12", "2026-11-10"];
        let old = &old[..old.len() + 1 - new.len()];
        let mut bookings = monthly(old, -60.0, "Nordnetz AG", "Strom");
        bookings.extend(monthly(new, -63.0, "Seaguard SE", "Strom"));
        bookings.push(("2026-12-14", -3.0, "Bakery", ""));
        let item = BudgetItem { payee: payee.map(str::to_string), ..cost("Strom", 60.0, 1) };
        let mut plan = plan([item], &bookings);
        plan.today = day("2026-12-18");
        plan.found = Default::default();
        let found = of(&plan, 1).unwrap();
        assert_eq!((found.payee.as_str(), found.amount, found.ended), ("Seaguard SE", euros(63.0), false));
        assert_eq!((found.missing_since, found.transactions.len()), (None, old.len() + new.len()));
        for stream in &plan.found().streams {
            assert_eq!(stream.has_ended(), stream.payee.starts_with("Nord"), "{stream:?}");
        }
        assert_eq!(plan.found().streams.iter().filter(|stream| stream.next.is_some()).count(), new.len() / 3);
        let view = recurring_payments(&plan, RecurringInput { include_ended: true, ..Default::default() }).unwrap();
        assert!(view.payments.iter().all(|payment| payment.budget_item.is_some()));
    }

    #[rstest]
    #[case::nothing(Some(" "), Some(1))]
    #[case::payee(Some("nordnetz"), Some(1))]
    #[case::other_payee(Some("Seaguard"), Some(0))]
    #[case::no_letters(Some("-"), None)]
    fn searches_payments(#[case] search: Option<&str>, #[case] expected: Option<usize>) {
        let plan = plan([], &monthly(&TENTH, -60.0, "Nordnetz AG", ""));
        let input = RecurringInput { search: search.map(str::to_string), ..Default::default() };
        assert_eq!(recurring_payments(&plan, input).ok().map(|view| view.payments.len()), expected);
    }

    /// The contract has ended, and what came after that is no new one.
    #[rstest]
    #[case::final_bill("Nordnetz", "2026-08-03", -37.5, "Nordnetz AG")]
    #[case::final_bill_of_the_same_amount("Nordnetz", "2026-08-03", -61.0, "Nordnetz AG")]
    #[case::paid_once_long_ago("Nordnetz; Seaguard", "2026-07-20", -60.0, "Seaguard SE")]
    fn an_ended_contract_stays_ended(#[case] payee: &str, #[case] on: &str, #[case] amount: f64, #[case] who: &str) {
        let months = ["2026-02-10", "2026-03-10", "2026-04-10", "2026-05-11", "2026-06-10"];
        let mut bookings = monthly(&months, -60.0, "Nordnetz AG", "Strom");
        bookings.extend([(on, amount, who, "Strom"), ("2026-12-14", -3.0, "Bakery", "")]);
        let item = BudgetItem { payee: Some(payee.to_string()), ..cost("Strom", 60.0, 1) };
        let found = of(&plan([item], &bookings), 1).unwrap();
        assert_eq!((found.due_date, found.ended), (None, true));
        // it belongs to the item nevertheless
        assert_eq!(found.transactions.len(), 6);
    }

    /// The plan knows that a monthly payment is a yearly one now.
    #[rstest]
    #[case::name("Cloud storage", None)]
    #[case::payee("Files", Some("Skybox"))]
    fn another_rhythm_in_the_plan(#[case] name: &str, #[case] payee: Option<&str>) {
        let months = ["2026-01-15", "2026-02-16", "2026-03-16", "2026-04-15", "2026-05-15"];
        let mut bookings = monthly(&months, -10.0, "Skybox", "Cloud storage");
        bookings.extend([("2026-06-15", -100.0, "Skybox", "Cloud storage"), ("2026-12-14", -3.0, "Bakery", "")]);
        let payee = payee.map(str::to_string);
        let before = BudgetItem { payee: payee.clone(), valid_to: Some(day("2026-05-31")), ..cost(name, 10.0, 1) };
        let now = BudgetItem { payee, valid_from: Some(day("2026-06-01")), ..cost(name, 100.0, 12) };
        let found = of(&plan([before, now], &bookings), 2).unwrap();
        assert_eq!((found.due_date, found.ended), (Some(day("2026-06-15")), false));
        assert_eq!((found.amount, found.transactions.len()), (euros(100.0), 6));
    }

    /// A budget such as food collects everything from its payees, whatever its amount is.
    #[rstest]
    #[case::one_purchase_is_the_whole_budget(50.0)]
    #[case::the_box_is_most_of_it(130.0)]
    #[case::more(400.0)]
    fn a_budget_collects_all_its_transactions(#[case] amount: f64) {
        let mut bookings = monthly(&TENTH, -120.0, "Green Box", "");
        bookings.extend([
            ("2026-11-20", -35.5, "Market Hall", ""),
            ("2026-12-02", -41.2, "Market Hall", ""),
            ("2026-12-09", -50.0, "Market Hall", ""),
        ]);
        let payee = Some("Market Hall; Green Box".to_string());
        let food = BudgetItem { cost_type: Some(CostType::Variable), payee, ..cost("Food", amount, 1) };
        let plan = plan([food], &bookings);
        let found = of(&plan, 1).unwrap();
        assert_eq!((found.transactions.len(), found.due_date), (8, None));
        // so the box is in the plan
        assert_eq!(not_in_plan(&plan).count(), 0);
    }

    #[rstest]
    #[case::checking(AccountKind::Checking, 1)]
    #[case::interest_on_a_loan(AccountKind::Loan, 0)]
    fn names_what_the_plan_lacks(#[case] kind: AccountKind, #[case] expected: usize) {
        let mut plan = plan([], &monthly(&TENTH, -12.0, "Loan Bank", "Interest"));
        plan.accounts[0].data.kind = kind;
        assert_eq!(not_in_plan(&plan).count(), expected);
        let input = RecurringInput { not_in_plan: true, ..Default::default() };
        assert_eq!(recurring_payments(&plan, input).unwrap().payments.len(), expected);
    }

    /// Two items want the same booking: the amount decides, or the longer name, or nobody.
    #[rstest]
    #[case::amount(("Car", 310.0), ("Home", 300.0), Some("Nordschutz"), "", [false, true])]
    #[case::amount_first(("Home", 300.0), ("Car", 310.0), Some("Nordschutz"), "", [true, false])]
    #[case::equal(("Car", 300.0), ("Home", 300.0), Some("Nordschutz"), "", [false, false])]
    #[case::longer_name(("Insurance", 300.0), ("Bike insurance", 290.0), None, "Bike insurance", [false, true])]
    fn a_booking_goes_to_the_item_it_fits_best(
        #[case] first: (&str, f64),
        #[case] second: (&str, f64),
        #[case] payee: Option<&str>,
        #[case] text: &str,
        #[case] expected: [bool; 2],
    ) {
        let items = [first, second]
            .map(|(name, amount)| BudgetItem { payee: payee.map(str::to_string), ..cost(name, amount, 12) });
        let bookings = [("2026-05-04", -300.0, "Nordschutz", text), ("2026-12-14", -3.0, "Bakery", "")];
        let plan = plan(items, &bookings);
        assert_eq!([1, 2].map(|id| of(&plan, id).is_some()), expected);
        for item in &plan.found().open {
            assert!(!expected.contains(&true) == (item.candidates.len() == 1), "{item:?}");
        }
    }

    /// Between the share and the full amount, nobody knows which one is debited.
    #[rstest]
    #[case::full(-98.0, Some(Debit::Full))]
    #[case::share(-51.0, Some(Debit::Share))]
    #[case::in_between(-72.0, None)]
    fn who_is_debited_is_not_guessed(#[case] amount: f64, #[case] debit: Option<Debit>) {
        let item = BudgetItem { split_by: 2.0, payee: Some("Nordnetz".to_string()), ..cost("Strom", 100.0, 1) };
        assert_eq!(of(&plan([item], &monthly(&TENTH, amount, "Nordnetz AG", "")), 1).unwrap().debit, debit);
    }

    // --- when the others pay ---

    /// A rent of 900 € for two, debited on the 10th.
    fn rent() -> BudgetItem {
        BudgetItem { split_by: 2.0, pot: Some("Bills".to_string()), ..cost("Rent", 900.0, 1) }
    }

    #[rstest]
    #[case::the_last_time_counts(&[("2026-11-12", 450.0, "Kim Muster", "rent 11/26"), ("2026-12-14", 450.0, "Kim Muster", "rent 12/26")], Some(4))]
    #[case::not_yet_this_month(&[("2026-11-28", 450.0, "Kim Muster", "rent 11/26")], Some(18))]
    #[case::before_the_due_date(&[("2026-12-08", 450.0, "Kim Muster", "rent 12/26")], Some(28))]
    #[case::another_amount(&[("2026-12-14", 450.0, "Kim Muster", "rent"), ("2026-12-15", 45.0, "Kim Muster", "rent a bike")], Some(4))]
    #[case::nearly_the_amount(&[("2026-12-14", 430.0, "Kim Muster", "rent")], Some(4))]
    #[case::for_something_else(&[("2026-12-14", 450.0, "Kim Muster", "holiday")], None)]
    #[case::refund_of_the_bill(&[("2026-12-14", 450.0, "Landlord", "rent")], None)]
    #[case::names_the_payee(&[("2026-12-14", 450.0, "Kim Muster", "landlord 12/26")], Some(4))]
    #[case::names_the_payee_with_another_amount(&[("2026-12-14", 45.0, "Kim Muster", "landlord 12/26")], None)]
    #[case::long_ago(&[("2026-08-14", 450.0, "Kim Muster", "rent 08/26")], None)]
    fn the_bookings_say_when_the_others_pay(#[case] paid: &[Short], #[case] expected: Option<i32>) {
        let mut bookings = monthly(&TENTH, -900.0, "Landlord", "Rent");
        bookings.extend_from_slice(paid);
        let found = plan([rent()], &bookings);
        assert_eq!(of(&found, 1).unwrap().others_pay_days_after, expected);
        // what is entered wins
        let entered = plan([BudgetItem { others_pay_days_after: Some(7), ..rent() }], &bookings);
        assert_eq!(of(&entered, 1).unwrap().others_pay_days_after, None);
        assert_eq!(completed(&entered, entered.item(1).unwrap()).others_pay_days_after, Some(7));
    }

    #[test]
    fn a_due_date_that_is_entered_counts_for_the_others_too() {
        let mut bookings = monthly(&TENTH, -900.0, "Landlord", "Rent");
        bookings.push(("2026-12-15", 450.0, "Kim Muster", "rent 12/26"));
        let plan = plan([BudgetItem { due_date: Some(day("2027-01-04")), ..rent() }], &bookings);
        assert_eq!(of(&plan, 1).unwrap().others_pay_days_after, Some(11));
    }

    /// 90 € every three months, half of it from somebody else.
    #[rstest]
    // the other half came at once; two of three refills are still to come, each with a third of my half
    #[case::with_the_bill(&[("2026-11-18", 45.0)], 60.0)]
    // a third of the other half came, and two thirds still come before the next bill
    #[case::every_month(&[("2026-11-18", 15.0)], 30.0)]
    #[case::every_month_since_long(&[("2026-09-18", 15.0), ("2026-10-18", 15.0), ("2026-11-18", 15.0)], 30.0)]
    fn the_others_can_pay_every_month(#[case] paid: &[(&str, f64)], #[case] target: f64) {
        let mut bookings = QUARTERS.to_vec();
        bookings.extend(paid.iter().map(|(date, amount)| (*date, *amount, "Kim Muster", "broadcasting")));
        let mut plan = quarterly(&bookings, "2026-12-10");
        plan.items[0].data.split_by = 2.0;
        plan.bookings.sort_by_key(|booking| booking.day);
        plan.found = Default::default();
        let view = reserve_target(&plan, plan.today);
        assert_eq!((view.missing.len(), view.target), (0, Some(euros(target))), "{view:?}");
    }

    #[rstest]
    #[case::yearly_once(12, &["2026-05-04"], Some(true))]
    #[case::yearly_twice(12, &["2025-06-20", "2026-05-04"], Some(false))]
    #[case::monthly_once(1, &["2026-12-10"], Some(false))]
    #[case::too_long_ago(12, &["2024-05-04"], Some(false))]
    fn one_bill_tells_the_date_roughly(#[case] interval: i32, #[case] days: &[&str], #[case] expected: Option<bool>) {
        let mut bookings = monthly(days, -80.0, "Seaguard", "");
        bookings.push(("2026-12-14", -3.0, "Bakery", ""));
        let item = BudgetItem { payee: Some("Seaguard".to_string()), ..cost("Car", 80.0, interval) };
        let plan = plan([item], &bookings);
        assert_eq!(booked(&plan, &plan.items[0]).map(|booked| booked.due_is_rough), expected);
    }

    /// Bills of earlier years belong to the item, but say nothing about the next one.
    #[test]
    fn earlier_bills_belong_to_the_item() {
        let bookings = [
            ("2024-03-01", -450.0, "Seaguard", ""),
            ("2025-02-03", -470.0, "Seaguard", ""),
            ("2026-03-20", -480.0, "Seaguard", ""),
            ("2026-04-01", -15.0, "Seaguard", "Fee"),
            ("2026-12-14", -3.0, "Bakery", ""),
        ];
        let item = BudgetItem { payee: Some("Seaguard".to_string()), ..cost("Car", 480.0, 12) };
        let found = of(&plan([item], &bookings), 1).unwrap();
        assert_eq!((found.due_date, found.transactions), (Some(day("2026-03-20")), vec![3, 2, 1]));
    }

    #[test]
    fn joint_accounts_are_not_in_the_sums() {
        let mut bookings = monthly(&TENTH, -800.0, "Landlord", "");
        bookings.extend(monthly(&TENTH, -60.0, "Nordnetz AG", ""));
        let mut plan = plan([], &bookings);
        plan.accounts[1].data.shared = true;
        plan.bookings.iter_mut().filter(|one| one.amount == euros(-800.0)).for_each(|one| one.account_id = 2);
        plan.found = Default::default();
        let sum = |account: Option<&str>| {
            let account = account.map(|name| NameOrId(name.to_string()));
            recurring_payments(&plan, RecurringInput { account, ..Default::default() }).unwrap().out_per_month
        };
        assert_eq!([sum(None), sum(Some("Main")), sum(Some("Pot account"))], [60.0, 60.0, 800.0].map(euros));
    }

    /// The text has the whole name of one item and a part of the other one, whose amount fits better.
    #[test]
    fn the_name_of_another_item_is_no_evidence() {
        let bookings = [("2025-11-20", -75.0, "Nordschutz", "Liability"), ("2026-11-25", -62.0, "Nordschutz", "Liability")];
        let both = plan([cost("Liability", 40.0, 12), cost("Dogliability", 66.0, 12)], &bookings);
        assert_eq!([1, 2].map(|id| of(&both, id).map(|found| found.payee)), [None, None]);
        assert_eq!(both.found().open.iter().map(|item| item.candidates.len()).collect::<Vec<_>>(), [1, 1]);
        let alone = plan([cost("Dogliability", 66.0, 12)], &bookings);
        assert_eq!(of(&alone, 1).unwrap().matched_by, MatchedBy::Word);
    }

    #[test]
    fn a_word_that_two_payments_have_decides_nothing() {
        let mut bookings = monthly(&TENTH, -12.5, "Nordschutz", "Insurance");
        bookings.extend(monthly(&TENTH, -13.0, "Seaguard", "Insurance"));
        let same = plan([cost("Dog insurance", 12.9, 1)], &bookings);
        assert_eq!(of(&same, 1), None);
        // the one with the exact amount is better, and then the other is clear as well
        let two = plan([cost("Dog insurance", 12.5, 1), cost("Cat insurance", 12.9, 1)], &bookings);
        assert_eq!([1, 2].map(|id| of(&two, id).unwrap().payee), ["Nordschutz", "Seaguard"]);
    }

    /// Without a rhythm, a word that many have needs the exact amount.
    #[rstest]
    #[case::exact_amount("Car insurance", -250.0, Some("2026-03-02"))]
    #[case::similar_amount("Car insurance", -260.0, None)]
    #[case::word_of_one_payee("Seaguard Plus", -260.0, Some("2026-03-02"))]
    fn a_yearly_bill_with_one_word(#[case] name: &str, #[case] amount: f64, #[case] due: Option<&str>) {
        let bookings = [
            ("2026-03-02", amount, "Seaguard SE", "Insurance K-17"),
            ("2026-06-01", -80.0, "Nordschutz", "Insurance"),
            ("2026-12-10", -5.0, "Bakery", ""),
        ];
        let plan = plan([cost(name, 250.0, 12)], &bookings);
        assert_eq!(of(&plan, 1).and_then(|found| found.due_date), due.map(day));
    }

    #[test]
    fn a_booking_from_years_ago_says_nothing() {
        let bookings = [("2024-03-01", -62.4, "Nordschutz", "Liability"), ("2026-12-10", -5.0, "Bakery", "")];
        assert_eq!(of(&plan([cost("Liability", 62.4, 12)], &bookings), 1), None);
    }

    #[test]
    fn an_entered_due_date_wins() {
        let item = BudgetItem { due_date: Some(day("2026-01-03")), ..cost("Strom", 60.0, 1) };
        let plan = plan([item], &monthly(&TENTH, -60.0, "Strom Nord", ""));
        assert_eq!(of(&plan, 1).unwrap().due_date, None);
        assert_eq!(completed(&plan, plan.item(1).unwrap()).due_date, Some(day("2026-01-03")));
        assert!(!is_due_by_bookings(&plan, 1));
    }

    #[rstest]
    #[case::full(-90.0, Some(Debit::Full))]
    #[case::share(-45.0, Some(Debit::Share))]
    fn the_bookings_say_who_is_debited(#[case] amount: f64, #[case] debit: Option<Debit>) {
        let item = BudgetItem { split_by: 2.0, ..cost("Strom", 90.0, 1) };
        let plan = plan([item], &monthly(&TENTH, amount, "Strom Nord", ""));
        assert_eq!(of(&plan, 1).unwrap().debit, debit);
    }

    #[test]
    fn a_transfer_is_no_expense_but_can_be_a_saving() {
        let saving = BudgetItem {
            kind: ItemKind::Saving,
            cost_type: None,
            pot: Some("Holiday".to_string()),
            ..cost("Trips", 60.0, 1)
        };
        let mut plan = plan([cost("Strom", 60.0, 1), saving], &monthly(&TENTH, -60.0, "Me", "Strom"));
        for booking in &mut plan.bookings {
            (booking.own_transfer, booking.other_account) = (true, Some(2));
        }
        plan.found = Default::default();
        assert_eq!(of(&plan, 1), None);
        assert_eq!(of(&plan, 2).unwrap().matched_by, MatchedBy::Name);
        assert_eq!(not_in_plan(&plan).count(), 0);
    }

    #[test]
    fn versions_share_their_bookings() {
        let old = BudgetItem { valid_to: Some(day("2026-10-31")), ..cost("Tonwelle", 11.0, 1) };
        let new = BudgetItem { valid_from: Some(day("2026-11-01")), ..cost("Tonwelle", 13.0, 1) };
        let mut bookings = monthly(&TENTH[..3], -11.0, "Tonwelle AB", "");
        bookings.extend(monthly(&TENTH[3..], -13.0, "Tonwelle AB", ""));
        let plan = plan([old, new], &bookings);
        let [old, new] = [1, 2].map(|id| of(&plan, id).unwrap());
        assert_eq!((old.transactions.len(), new.transactions.len()), (5, 5));
        assert_eq!((new.amount_before, new.changed_on), (Some(euros(11.0)), Some(day("2026-11-10"))));
        assert_eq!(new.planned_amount, None);
    }

    #[test]
    fn a_version_without_a_bill_so_far_is_not_contradicted() {
        let old = BudgetItem { valid_to: Some(day("2026-11-30")), ..cost("Garage costs", 60.0, 12) };
        let new = BudgetItem { valid_from: Some(day("2026-12-01")), ..cost("Garage costs", 110.0, 12) };
        let plan = plan([old, new], &[("2026-10-08", -55.0, "Garage costs", "")]);
        assert_eq!([1, 2].map(|id| of(&plan, id).unwrap().planned_amount), [Some(euros(60.0)), None]);
    }

    #[test]
    fn a_price_change_shows_next_to_the_plan() {
        let mut bookings = monthly(&TENTH[..3], -11.0, "Tonwelle AB", "");
        bookings.extend(monthly(&TENTH[3..], -13.0, "Tonwelle AB", ""));
        let found = of(&plan([cost("Tonwelle", 11.0, 1)], &bookings), 1).unwrap();
        assert_eq!((found.amount, found.planned_amount), (euros(13.0), Some(euros(11.0))));
        assert_eq!(found.changed_on, Some(day("2026-11-10")));
    }

    #[test]
    fn a_budget_for_purchases_collects_them_without_a_due_date() {
        let food = BudgetItem {
            cost_type: Some(CostType::Variable),
            payee: Some("Frischmarkt; Bakery".to_string()),
            ..cost("Food", 300.0, 1)
        };
        let bookings = [
            ("2026-11-02", -40.0, "FRISCHMARKT 12", ""),
            ("2026-11-09", -3.0, "Bakery", ""),
            ("2026-11-27", -55.0, "Frischmarkt", ""),
            ("2026-11-28", -9.0, "Cinema", ""),
        ];
        let plan = plan([food], &bookings);
        let found = of(&plan, 1).unwrap();
        assert_eq!((found.transactions, found.due_date, found.planned_amount), (vec![3, 2, 1], None, None));
        assert!(plan.found().open.is_empty());
    }

    // --- bills that are booked or not ---

    /// A quarterly bill of 90 € on the 15th, paid from an account that is filled on the 1st.
    fn quarterly(bookings: &[Short], today: &str) -> Plan {
        let item = BudgetItem { pot: Some("Bills".to_string()), ..cost("Broadcasting", 90.0, 3) };
        let mut plan = plan([item], bookings);
        plan.today = day(today);
        plan.settings = Settings {
            reserve_account: Some("Main".to_string()),
            reserve_pots: vec!["Bills".to_string()],
            refill_day: Some(1),
            ..Default::default()
        };
        plan.found = Default::default();
        plan
    }

    const QUARTERS: [Short; 4] = [
        ("2026-02-16", -90.0, "Broadcasting service", ""),
        ("2026-05-15", -90.0, "Broadcasting service", ""),
        ("2026-08-17", -90.0, "Broadcasting service", ""),
        ("2026-11-16", -90.0, "Broadcasting service", ""),
    ];

    #[rstest]
    // booked on the day itself: the bill is paid, and three refills come before the next one
    #[case::booked_today(4, "2026-11-16", 0.0, "2027-02-15")]
    // not booked yet, so the money still has to be there
    #[case::due_today(3, "2026-11-16", 90.0, "2026-11-16")]
    #[case::late(3, "2026-11-18", 90.0, "2026-11-16")]
    // before the day
    #[case::before(3, "2026-11-10", 90.0, "2026-11-16")]
    fn the_target_knows_which_bills_are_booked(
        #[case] booked: usize,
        #[case] today: &str,
        #[case] target: f64,
        #[case] due: &str,
    ) {
        let plan = quarterly(&QUARTERS[..booked], today);
        let view = reserve_target(&plan, plan.today);
        assert_eq!(view.missing, [], "{view:?}");
        assert_eq!((view.target, view.items[0].due), (Some(euros(target)), day(due)));
        assert!(view.items[0].due_from_transactions);
    }

    #[test]
    fn a_bill_that_was_paid_early_is_not_upcoming() {
        let mut bookings = QUARTERS.to_vec();
        let upcoming = |bookings: &[Short]| {
            let plan = quarterly(bookings, "2026-11-12");
            let payments = upcoming_payments(&plan, day("2027-03-01"));
            payments.iter().map(|payment| payment.date).collect::<Vec<_>>()
        };
        assert_eq!(upcoming(&bookings[..3]), [day("2026-11-15"), day("2027-02-15")]);
        bookings[3].0 = "2026-11-11";
        assert_eq!(upcoming(&bookings), [day("2027-02-15")]);
    }

    /// The bookings of the account may simply not be imported yet.
    #[test]
    fn without_newer_bookings_an_old_bill_counts_as_paid() {
        let item = |plan: &Plan| plan.item(1).unwrap().clone();
        let state = |bookings: &[Short], today: &str| {
            let plan = quarterly(bookings, today);
            bill_state(&plan, &item(&plan), day("2026-11-15"), plan.today)
        };
        assert_eq!(state(&QUARTERS[..3], "2026-11-17"), BillState::Open);
        assert_eq!(state(&QUARTERS[..3], "2026-12-05"), BillState::Unknown);
        let mut others = QUARTERS[..3].to_vec();
        others.push(("2026-12-04", -3.0, "Bakery", ""));
        assert_eq!(state(&others, "2026-12-05"), BillState::Open);
        assert_eq!(state(&QUARTERS, "2026-12-05"), BillState::Booked);
    }

    // --- the demo data ---

    /// The demo plan with its transactions on 1 January 2027, and changes to the plan before it is imported.
    fn demo(change: impl Fn(&mut serde_json::Map<String, serde_json::Value>)) -> Plan {
        let examples = concat!(env!("CARGO_MANIFEST_DIR"), "/../doc/examples");
        let mut plan: serde_json::Value =
            serde_json::from_str(include_str!("../../../doc/examples/demo-plan.json")).unwrap();
        plan["budget_items"].as_array_mut().unwrap().iter_mut().for_each(|item| change(item.as_object_mut().unwrap()));
        let mut connection = crate::database::test_connection();
        tools::run(&mut connection, "import_plan", json!({ "plan": plan })).unwrap();
        for account in
            ["Main account", "Bills account", "Daily life card", "Savings account", "Holiday savings", "Cat savings"]
        {
            let path = format!("{examples}/transactions/{}.csv", account.to_lowercase().replace(' ', "-"));
            for added in [true, false] {
                let input = json!({ "account": account, "path": path });
                let summary = tools::run(&mut connection, "import_transactions", input).unwrap();
                assert_eq!((&summary["warnings"], summary["added"] != 0), (&json!([]), added), "{summary}");
            }
        }
        store::load(&mut connection, day("2027-01-01")).unwrap()
    }

    /// Nobody has to enter when something is due: the transactions say the same as the plan.
    #[test]
    fn the_demo_plan_works_without_due_dates() {
        let entered = demo(|_| {});
        let derived = demo(|item| {
            item.remove("due_date");
            item.remove("debit");
        });
        let is_due = |plan: &Plan, item: &Row<BudgetItem>| {
            let next = super::super::budget::due_dates(&completed(plan, item), plan.today).next();
            next.map(working_day)
        };
        for (entered_item, derived_item) in entered.items.iter().zip(&derived.items) {
            if let Some(expected) = is_due(&entered, entered_item) {
                // a single booking after a weekend does not tell on which day of the weekend the bill was due
                let found = is_due(&derived, derived_item).unwrap_or_else(|| panic!("{}", entered_item.name));
                let days = (found.0 - expected.0).num_days();
                assert!((0..=1).contains(&days), "{}: {found} instead of {expected}", entered_item.name);
            }
            assert_eq!(completed(&derived, derived_item).debit, entered_item.debit, "{}", entered_item.name);
        }
        let [entered, derived] = [&entered, &derived].map(|plan| reserve_target(plan, plan.today));
        assert_eq!((derived.target, derived.difference), (Some(euros(202.29)), Some(euros(-50.43))));
        assert_eq!((derived.target, derived.missing), (entered.target, entered.missing));
    }

    #[test]
    fn the_demo_transactions_show_what_recurring_payments_are() {
        let plan = demo(|_| {});
        let view = recurring_payments(&plan, RecurringInput { include_ended: true, ..Default::default() }).unwrap();
        let called = |text: &str| {
            let of = |payment: &&RecurringPayment| payment.payee.contains(text) && payment.direction == Direction::Out;
            view.payments.iter().filter(of).collect::<Vec<_>>()
        };
        let music = called("Tonwelle")[0];
        assert_eq!((music.amount_before, music.changed_on), (Some(euros(14.99)), Some(day("2026-09-21"))));
        // two contracts with one insurer, and a shop behind a payment service
        assert_eq!(called("Muster Versicherung").len(), 2);
        assert_eq!(called("Fotomuster")[0].amount, euros(3.99));
        assert_eq!(called("Lichtspiel")[0].status, StreamStatus::Ended);
        // groceries are irregular, and transfers to my own pots are no spending
        assert!(called("FRISCHMARKT").is_empty() && called("Cafe").is_empty());
        let transfers = called("Alex Example");
        assert!(transfers.len() == 5 && transfers.iter().all(|one| one.own_transfer && one.other_account.is_some()));
        assert_eq!(view.items_without_transactions, []);
        let not_planned: Vec<_> = not_in_plan(&plan).map(|stream| stream.payee.as_str()).collect();
        assert_eq!(not_planned, ["Fotomuster", "Demo Loan Bank"]);
    }
}
