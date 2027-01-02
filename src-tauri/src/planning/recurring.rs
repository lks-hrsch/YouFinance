//! Payments that come back: found in the bookings alone, without the plan.
//!
//! Bookings are taken apart by account, direction, currency and payee. One payee can have several contracts, and a shop
//! can have many purchases and none. So a stream is a chain of bookings every 1, 2, 3, 6 or 12 months that explains
//! nearly everything there is of its kind:
//!
//! 1. equal amounts, whatever else the payee books,
//! 2. one amount that goes on where another one stopped: a price change,
//! 3. similar amounts, then any amounts, but only if the payee books little else,
//! 4. two bookings half a year or a year apart.
//!
//! Banks book on working days. So every stream has a nominal day of the month, and its bookings lie on the working day
//! after it (direct debits) or before it (many salaries), give or take a few days.

use std::{
    cell::RefCell,
    collections::{
        BTreeMap,
        HashMap,
    },
    rc::Rc,
};

use chrono::Datelike;

use super::{
    bookings::{
        payees,
        Booking,
    },
    reserve::{
        working_day,
        working_day_before,
    },
    types::*,
};

const INTERVALS: [i32; 5] = [1, 2, 3, 6, 12];
/// Of the months in which a payment is expected
const MIN_SEEN: f64 = 0.75;
/// Days between a booking and its nominal day
const EQUAL_AMOUNT_DAYS: i64 = 5;
const SIMILAR_AMOUNT_DAYS: i64 = 3;
const ANY_AMOUNT_DAYS: i64 = 2;
/// A few bookings of different amounts are a rhythm only if they fit exactly
const FEW_BOOKINGS_DAYS: i64 = 1;
/// For intervals of 6 and 12 months: an invoice comes when somebody writes it
const LONG_INTERVAL_DAYS: i64 = 10;
/// Largest ratio of two amounts that count as similar
const SIMILAR: f64 = 1.25;
/// The same for two bookings of a payee that has others too
const YEARLY_RISE: f64 = 1.1;
/// Largest ratio of a price change
const PRICE_CHANGE: f64 = 2.0;
/// Equal amounts more often than this per month are purchases
const MAX_PER_MONTH: f64 = 3.5;
/// For equal amounts of a payee with many other bookings
const BUSY_SHOP_DAYS: i64 = 2;
/// Days after the expected one on which a payment can still be booked
pub const GRACE_DAYS: i64 = 5;
const LONG_INTERVAL_GRACE_DAYS: i64 = 14;
/// A bill every 6 or 12 months that is this late does not come any more
const LONG_INTERVAL_END_DAYS: i64 = 60;

/// A payment that comes back.
#[derive(Clone, Debug, PartialEq)]
pub struct Stream {
    pub account_id: i32,
    pub incoming: bool,
    pub currency: String,
    /// As in the last booking
    pub payee: String,
    pub interval_months: i32,
    /// Day of the month, 31 is the last one
    pub day: i32,
    /// Booked on the working day before a weekend or holiday instead of the one after
    pub early: bool,
    /// Positions in the list of bookings with the month each one counts for, oldest first
    pub bookings: Vec<(Month, usize)>,
    pub own_transfer: bool,
    pub other_account: Option<i32>,
    /// Without sign
    pub last_amount: Money,
    /// The amount to expect: the last one, or the average of a year if it varies
    pub usual_amount: Money,
    pub varies: bool,
    /// Amount before the last price change, and the first booking after it
    pub changed: Option<(Money, Day)>,
    pub first: Day,
    pub last: Day,
    pub status: StreamStatus,
    /// Next expected day from today on. `None` if the payment ended
    pub next: Option<Day>,
    /// Day on which it was expected, but not booked
    pub missing_since: Option<Day>,
}

impl Stream {
    /// Per month in cents, not rounded.
    pub fn monthly(&self) -> f64 {
        self.usual_amount.cents() / f64::from(self.interval_months)
    }

    /// When the payment of a month is booked.
    pub fn booked_on(&self, month: Month) -> Day {
        moved(month.day(self.day), self.early)
    }

    /// Expected booking days after the last one, without end.
    pub fn expected(&self) -> impl Iterator<Item = Day> + '_ {
        let last = self.bookings.last().map(|(month, _)| *month).unwrap_or_default();
        (1..).map(move |n| self.booked_on(last.add(n * self.interval_months)))
    }

    /// A due date as it would be entered: one that repeats on the right day. Not the 28th of February for the 31st.
    pub fn due_date(&self) -> Day {
        let last = self.bookings.last().map(|(month, _)| *month).unwrap_or_default();
        let dates = (0..=48 / self.interval_months).map(|n| last.add(-n * self.interval_months).day(self.day));
        let best = |a: Day, b: Day| if day_of_month(b) > day_of_month(a) { b } else { a };
        dates.reduce(best).unwrap_or_default()
    }

    /// Days after the expected one on which the payment can still be booked.
    pub fn grace_days(&self) -> i64 {
        if self.interval_months > 3 {
            LONG_INTERVAL_GRACE_DAYS
        } else {
            GRACE_DAYS
        }
    }

    pub fn has_ended(&self) -> bool {
        self.status == StreamStatus::Ended
    }
}

fn day_of_month(day: Day) -> i64 {
    (day.0 - day.month().first().0).num_days() + 1
}

fn moved(day: Day, early: bool) -> Day {
    if early {
        working_day_before(day)
    } else {
        working_day(day)
    }
}

fn days_between(from: Day, to: Day) -> i64 {
    (to.0 - from.0).num_days()
}

fn months_between(from: Month, to: Month) -> i32 {
    (to.year() - from.year()) * 12 + to.number() - from.number()
}

fn ratio(a: i64, b: i64) -> f64 {
    a.max(b) as f64 / a.min(b).max(1) as f64
}

/// All streams, those that were booked last first. `bookings` are in order of their day.
pub fn streams(bookings: &[Booking], today: Day) -> Vec<Stream> {
    let payees = payees(bookings);
    let mut groups: BTreeMap<_, Vec<usize>> = BTreeMap::new();
    let mut known_until: BTreeMap<i32, Day> = BTreeMap::new();
    for (index, booking) in bookings.iter().enumerate().filter(|(_, booking)| booking.day <= today) {
        known_until.insert(booking.account_id, booking.day);
        if booking.amount != Money::ZERO {
            // my own name says nothing about a transfer, the other account does
            let transfer = booking.own_transfer.then_some(booking.other_account);
            let payee = if transfer.flatten().is_some() { usize::MAX } else { payees.group[index] };
            let incoming = booking.amount > Money::ZERO;
            let key = (booking.account_id, incoming, booking.currency.as_str(), transfer, payee);
            groups.entry(key).or_default().push(index);
        }
    }
    let calendar = Calendar::default();
    let mut found: Vec<Stream> = groups
        .into_values()
        .flat_map(|group| {
            let chains = Finder::new(bookings, group, &calendar).chains();
            chains.into_iter().map(|chain| stream(bookings, &payees.name, chain, &known_until, today))
        })
        .collect();
    found.sort_by_key(|stream| (std::cmp::Reverse(stream.last), stream.bookings.last().map(|(_, index)| *index)));
    found
}

// --- finding -----------------------------------------------------------------------------------------------------------

/// Bookings every `interval` months, oldest first, each with the month it counts for.
#[derive(Clone, Debug)]
struct Chain {
    interval: i32,
    day: i32,
    early: bool,
    /// Days between the nominal day and the booking that fits worst. Of eight bookings, one may be off
    worst: i64,
    bookings: Vec<(Month, usize)>,
}

impl Chain {
    fn first(&self) -> (Month, usize) {
        self.bookings[0]
    }

    fn last(&self) -> (Month, usize) {
        self.bookings[self.bookings.len() - 1]
    }

    fn months(&self) -> i32 {
        months_between(self.first().0, self.last().0)
    }
}

/// A day as a number: comparing thousands of them is most of the work here.
fn number(day: Day) -> i64 {
    day.0.num_days_from_ce().into()
}

/// For each day of a month, the last working day up to it and the first one from it on.
type WorkingDays = Rc<Vec<(i64, i64)>>;

/// The months are remembered, because the same ones are needed again and again.
#[derive(Default)]
struct Calendar(RefCell<HashMap<Month, WorkingDays>>);

impl Calendar {
    fn month(&self, month: Month) -> WorkingDays {
        let mut months = self.0.borrow_mut();
        let days = months.entry(month).or_insert_with(|| {
            let days = (1..=31).map(|day| month.day(day));
            Rc::new(days.map(|day| (number(working_day_before(day)), number(working_day(day)))).collect())
        });
        days.clone()
    }
}

/// The bookings of one payee in one direction. Positions are those in this list, which is in order of the days.
struct Finder<'a> {
    calendar: &'a Calendar,
    days: Vec<Day>,
    /// In cents, without sign
    amounts: Vec<i64>,
    /// Only the letters, because digits are often a date or a running number
    texts: Vec<String>,
    /// Positions in the list of all bookings
    origin: Vec<usize>,
    used: Vec<bool>,
    chains: Vec<Chain>,
}

impl<'a> Finder<'a> {
    fn new(bookings: &[Booking], group: Vec<usize>, calendar: &'a Calendar) -> Self {
        Finder {
            calendar,
            days: group.iter().map(|index| bookings[*index].day).collect(),
            amounts: group.iter().map(|index| bookings[*index].amount.0.abs()).collect(),
            texts: group.iter().map(|index| bookings[*index].text.chars().filter(|c| c.is_alphabetic()).collect()).collect(),
            used: vec![false; group.len()],
            origin: group,
            chains: Vec::new(),
        }
    }

    fn chains(mut self) -> Vec<Chain> {
        if self.days.len() < 2 {
            return Vec::new();
        }
        self.equal_amounts();
        self.price_changes();
        self.fill_gaps();
        let months = days_between(self.days[0], self.days[self.days.len() - 1]) as f64 / 30.0;
        // a shop: amounts that differ say nothing about a contract
        if (self.unused().len() as f64) <= (2.0 * months).max(6.0) {
            self.different_amounts(|a, b| ratio(a, b) <= SIMILAR);
            self.different_amounts(|_, _| true);
            self.price_changes();
            self.fill_gaps();
        }
        self.two_bookings();
        let origin = self.origin;
        for chain in &mut self.chains {
            chain.bookings.iter_mut().for_each(|(_, position)| *position = origin[*position]);
        }
        self.chains
    }

    fn unused(&self) -> Vec<usize> {
        (0..self.days.len()).filter(|position| !self.used[*position]).collect()
    }

    fn mark(&mut self, chain: &Chain, used: bool) {
        chain.bookings.iter().for_each(|(_, position)| self.used[*position] = used);
    }

    /// Bookings of `pool` that belong to no chain, in the time of this one and an interval before and after it.
    fn left_over(&self, chain: &Chain, pool: &[usize]) -> usize {
        let from = self.days[chain.first().1].add_months(-chain.interval);
        let to = self.days[chain.last().1].add_months(chain.interval);
        let in_time = pool.iter().filter(|position| (from..=to).contains(&self.days[**position]));
        in_time.filter(|position| !self.used[**position]).count()
    }

    /// The same amount again and again.
    fn equal_amounts(&mut self) {
        let mut amounts: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
        for (position, amount) in self.amounts.iter().enumerate() {
            amounts.entry(*amount).or_default().push(position);
        }
        for pool in amounts.into_values().filter(|pool| pool.len() >= 3) {
            let months = days_between(self.days[pool[0]], self.days[pool[pool.len() - 1]]) as f64 / 30.0 + 1.0;
            if pool.len() as f64 / months > MAX_PER_MONTH {
                continue;
            }
            let mut found = Vec::new();
            for start in pool.iter().rev() {
                while !self.used[*start] {
                    let chain = INTERVALS.iter().find_map(|interval| {
                        let chain = self.follow(&pool, *start, *interval, 3, &|_, _| true)?;
                        self.is_regular(&chain).then_some(chain)
                    });
                    let Some(chain) = chain.map(|chain| self.nearest(chain, &pool)) else { break };
                    self.mark(&chain, true);
                    found.push(chain);
                }
            }
            // purchases that happen to cost the same leave many over
            while let Some(wrong) =
                found.iter().position(|chain| self.left_over(chain, &pool) > (chain.bookings.len() / 4).max(1))
            {
                let wrong = found.remove(wrong);
                self.mark(&wrong, false);
            }
            // an amount that mostly comes at other times is a usual price
            let in_chains: usize = found.iter().map(|chain| chain.bookings.len()).sum();
            if pool.len() > 2 * in_chains {
                found.iter().for_each(|chain| self.mark(chain, false));
                continue;
            }
            self.chains.extend(found);
        }
    }

    /// Bookings of a payee that has little else.
    fn different_amounts(&mut self, similar: fn(i64, i64) -> bool) {
        for start in self.unused().into_iter().rev() {
            if self.used[start] {
                continue;
            }
            let pool = self.unused();
            let chain = INTERVALS.iter().find_map(|interval| {
                let any_amount = similar(1, i64::MAX);
                if any_amount && *interval > 3 {
                    return None;
                }
                let chain = self.follow(&pool, start, *interval, if any_amount { 4 } else { 3 }, &similar)?;
                let count = chain.bookings.len();
                let days = match count {
                    3 => FEW_BOOKINGS_DAYS,
                    4 | 5 if any_amount => FEW_BOOKINGS_DAYS,
                    _ if any_amount => ANY_AMOUNT_DAYS,
                    _ => SIMILAR_AMOUNT_DAYS,
                };
                let amounts = || chain.bookings.iter().map(|(_, position)| self.amounts[*position]);
                let steady = count >= 6 || ratio(amounts().max()?, amounts().min()?) <= 3.0;
                // what else there is, and how much of it is of this kind
                let is_other = |position: &usize| chain.bookings.iter().all(|(_, member)| member != position);
                let others: Vec<usize> = pool.iter().copied().filter(is_other).collect();
                let is_alike = |position: &usize| amounts().any(|amount| similar(amount, self.amounts[*position]));
                let alike: Vec<usize> = others.iter().copied().filter(is_alike).collect();
                let fits = chain.worst <= allowed_days(*interval, days)
                    && steady
                    && self.left_over(&chain, &alike) <= count / 5
                    && self.left_over(&chain, &others) <= if count >= 6 { count } else { count / 3 };
                fits.then_some(chain)
            });
            if let Some(chain) = chain {
                self.mark(&chain, true);
                self.chains.push(chain);
            }
        }
    }

    /// Twice at the same time of the year, and the payee has little else.
    fn two_bookings(&mut self) {
        for start in self.unused().into_iter().rev() {
            let pool = self.unused();
            if self.used[start] || pool.len() < 2 {
                continue;
            }
            let chain = [6, 12].iter().find_map(|interval| {
                let chain = self.follow(&pool, start, *interval, 2, &|a, b| ratio(a, b) <= SIMILAR)?;
                let change = ratio(self.amounts[chain.first().1], self.amounts[chain.last().1]);
                let others = self.left_over(&chain, &pool) - chain.bookings.len();
                let fits = match others {
                    0 if self.chains.is_empty() => true,
                    0 | 1 => change <= YEARLY_RISE,
                    _ => others == 2 && change == 1.0,
                };
                (chain.worst <= LONG_INTERVAL_DAYS && fits).then_some(chain)
            });
            if let Some(chain) = chain {
                self.mark(&chain, true);
                self.chains.push(chain);
            }
        }
    }

    /// From a booking back in time, step by step. Up to three months, one payment in a row can be missing.
    fn follow(
        &self,
        pool: &[usize],
        start: usize,
        interval: i32,
        at_least: usize,
        similar: &dyn Fn(i64, i64) -> bool,
    ) -> Option<Chain> {
        let (window, may_miss) = if interval <= 3 { (9, 1) } else { (15, 0) };
        let first = self.days[pool[0]];
        let mut steps = vec![(0, start)];
        let mut missed = 0;
        for step in 1.. {
            let expected = self.days[start].add_months(-step * interval);
            if missed > may_miss || expected.add_days(window) < first {
                break;
            }
            let (_, last) = steps[steps.len() - 1];
            let from = pool.partition_point(|position| self.days[*position] < expected.add_days(-window));
            let near = pool[from..].iter().take_while(|position| self.days[**position] <= expected.add_days(window));
            let next = near
                .filter(|position| !self.used[**position] && **position < last)
                .filter(|position| similar(self.amounts[last], self.amounts[**position]))
                .min_by_key(|position| {
                    let days = days_between(expected, self.days[**position]).abs();
                    (self.amounts[**position] != self.amounts[last], days)
                });
            match next {
                Some(next) => {
                    steps.push((step, *next));
                    missed = 0;
                }
                None => missed += 1,
            }
        }
        let seen = steps.len() as f64 / f64::from(steps[steps.len() - 1].0 + 1);
        if steps.len() < at_least || seen < MIN_SEEN {
            return None;
        }
        steps.reverse();
        self.fit(steps.into_iter().map(|(step, position)| (-step, position)).collect(), interval)
    }

    /// The nominal day that explains most bookings. `steps` counts intervals. Of days that explain them equally well, the
    /// earliest one is the careful choice.
    fn fit(&self, steps: Vec<(i32, usize)>, interval: i32) -> Option<Chain> {
        let (last_step, last) = *steps.last()?;
        let last_day = self.days[last];
        let booked: Vec<i64> = steps.iter().map(|(_, position)| number(self.days[*position])).collect();
        let mut best: Option<((usize, i64, bool, i32), Month)> = None;
        for month in (-1..=1).map(|n| last_day.month().add(n)) {
            let months = self.months(month, &steps, interval);
            for day in (1..=31).filter(|day| days_between(month.day(*day), last_day).abs() <= 12) {
                let (mut off, mut days) = ([0, 0], [0, 0]);
                for (month, booked) in months.iter().zip(&booked) {
                    let (before, after) = month[day as usize - 1];
                    for (early, target) in [(0, after), (1, before)] {
                        off[early] += usize::from(target != *booked);
                        days[early] += (target - booked).abs();
                    }
                }
                for early in [false, true] {
                    let score = (off[usize::from(early)], days[usize::from(early)], early, day);
                    if best.as_ref().is_none_or(|(best, _)| score < *best) {
                        best = Some((score, month));
                    }
                }
            }
        }
        let ((_, _, early, day), month) = best?;
        let months = self.months(month, &steps, interval);
        let mut days: Vec<i64> = months
            .iter()
            .zip(&booked)
            .map(|(month, booked)| {
                let (before, after) = month[day as usize - 1];
                (before - booked).max(booked - after).max(0)
            })
            .collect();
        days.sort_unstable();
        let worst = days[days.len() - 1 - days.len() / 8];
        let bookings = steps.iter().map(|(step, position)| (month.add((step - last_step) * interval), *position));
        Some(Chain { interval, day, early, worst, bookings: bookings.collect() })
    }

    /// Working days of the months for which the steps count, if the last one counts for `month`.
    fn months(&self, month: Month, steps: &[(i32, usize)], interval: i32) -> Vec<WorkingDays> {
        let last = steps.last().map_or(0, |(step, _)| *step);
        steps.iter().map(|(step, _)| self.calendar.month(month.add((step - last) * interval))).collect()
    }

    /// With the day known, a booking right on it is a better one than another a few days off.
    fn nearest(&self, mut chain: Chain, pool: &[usize]) -> Chain {
        for index in 0..chain.bookings.len() {
            let (month, current) = chain.bookings[index];
            let target = moved(month.day(chain.day), chain.early);
            let distance = |position: usize| days_between(target, self.days[position]).abs();
            let free = |position: &&usize| {
                !self.used[**position] && chain.bookings.iter().all(|(_, member)| member != *position)
            };
            let from = pool.partition_point(|position| self.days[*position] < target.add_days(-EQUAL_AMOUNT_DAYS));
            let near = pool[from..].iter().take_while(|position| distance(**position) <= EQUAL_AMOUNT_DAYS);
            if let Some(better) = near.filter(free).min_by_key(|position| distance(**position)) {
                if distance(*better) < distance(current) {
                    chain.bookings[index].1 = *better;
                }
            }
        }
        chain
    }

    /// Joins chains of which one goes on where the other one stopped.
    fn price_changes(&mut self) {
        loop {
            let mut best: Option<(f64, usize, usize, Chain)> = None;
            for (old_index, old) in self.chains.iter().enumerate() {
                for (new_index, new) in self.chains.iter().enumerate() {
                    if old_index == new_index || old.interval != new.interval {
                        continue;
                    }
                    let change = ratio(self.amounts[old.last().1], self.amounts[new.first().1]);
                    if change > PRICE_CHANGE || best.as_ref().is_some_and(|(best, ..)| change >= *best) {
                        continue;
                    }
                    if let Some(joined) = self.joined(old, new) {
                        best = Some((change, old_index, new_index, joined));
                    }
                }
            }
            let Some((_, old, new, joined)) = best else { return };
            self.chains.remove(old.max(new));
            self.chains.remove(old.min(new));
            self.chains.push(joined);
        }
    }

    fn joined(&self, old: &Chain, new: &Chain) -> Option<Chain> {
        let days = days_between(self.days[old.last().1], self.days[new.first().1]);
        let gap = (days as f64 / 30.44 / f64::from(old.interval)).round() as i32;
        if gap < 1 || gap > if old.interval <= 3 { 2 } else { 1 } {
            return None;
        }
        let step = |chain: &Chain, month: Month| months_between(chain.first().0, month) / chain.interval;
        let offset = step(old, old.last().0) + gap;
        let steps = old.bookings.iter().map(|(month, position)| (step(old, *month), *position));
        let steps = steps.chain(new.bookings.iter().map(|(month, position)| (offset + step(new, *month), *position)));
        let joined = self.fit(steps.collect(), old.interval)?;
        self.is_regular(&joined).then_some(joined)
    }

    /// Whether equal amounts are close enough to their days. The more else the payee books, the more likely some purchases
    /// lie a month apart by chance, but then not that exactly.
    fn is_regular(&self, chain: &Chain) -> bool {
        let count = chain.bookings.len();
        let is_member = |position: &usize| chain.bookings.iter().any(|(_, member)| member == position);
        let others: Vec<usize> = self.unused().into_iter().filter(|position| !is_member(position)).collect();
        let days = match self.left_over(chain, &others) {
            others if others <= (count / 2).max(2) => allowed_days(chain.interval, EQUAL_AMOUNT_DAYS),
            others if others <= (count * 2).max(6) => SIMILAR_AMOUNT_DAYS,
            _ if count > 5 => BUSY_SHOP_DAYS,
            _ if count > 3 || chain.interval == 1 => FEW_BOOKINGS_DAYS,
            _ => return false,
        };
        chain.worst <= days
    }

    /// Single bookings of another amount in a month that is missing, or right before or after a chain: a new price that
    /// was paid only once or twice so far, or a salary with a bonus.
    fn fill_gaps(&mut self) {
        for index in 0..self.chains.len() {
            let mut months: Vec<Month> = Vec::new();
            loop {
                let chain = &self.chains[index];
                let (first, last) = (chain.first().0, chain.last().0);
                let inside = (1..chain.months() / chain.interval).map(|n| first.add(n * chain.interval));
                // the new price can also follow a month that is missing
                let reach = if chain.interval <= 3 { 2 } else { 1 };
                let around = (1..=reach).flat_map(|n| [last.add(n * chain.interval), first.add(-n * chain.interval)]);
                let next = inside
                    .chain(around)
                    .find(|month| !months.contains(month) && chain.bookings.iter().all(|(known, _)| known != month));
                let Some(month) = next else { break };
                months.push(month);
                if let Some(position) = self.for_month(chain, month) {
                    self.used[position] = true;
                    let chain = &mut self.chains[index];
                    let place = chain.bookings.partition_point(|(known, _)| *known < month);
                    chain.bookings.insert(place, (month, position));
                }
            }
        }
    }

    /// The booking that can only be the one of this month.
    fn for_month(&self, chain: &Chain, month: Month) -> Option<usize> {
        let days = allowed_days(chain.interval, EQUAL_AMOUNT_DAYS);
        let nominal = month.day(chain.day);
        let (from, to) = (working_day_before(nominal).add_days(-days), working_day(nominal).add_days(days));
        // compared with the payment before, or else the one after
        let before = chain.bookings.iter().rev().find(|(known, _)| *known < month).or(chain.bookings.first())?;
        let usual = self.amounts[before.1];
        let has_same_text = |position: usize| {
            let text = &self.texts[before.1];
            !text.is_empty() && self.texts[position] == *text
        };
        let candidate = self
            .unused()
            .into_iter()
            .filter(|position| (from..=to).contains(&self.days[*position]))
            .filter(|position| ratio(self.amounts[*position], usual) <= PRICE_CHANGE)
            .min_by(|a, b| {
                let change = ratio(self.amounts[*a], usual).total_cmp(&ratio(self.amounts[*b], usual));
                has_same_text(*b).cmp(&has_same_text(*a)).then(change)
            })?;
        // if the payee has many other bookings, one of them lies here by chance, unless the text tells them apart
        let is_alike = |position: &usize| !has_same_text(candidate) || has_same_text(*position);
        let alike: Vec<usize> = self.unused().into_iter().filter(is_alike).collect();
        let others = self.left_over(chain, &alike).saturating_sub(1);
        let quiet = others <= (chain.bookings.len() / 4).max(2);
        let again = [-2, -1, 1, 2].iter().any(|n| {
            let other = moved(month.add(n * chain.interval).day(chain.day), chain.early);
            self.unused().into_iter().any(|position| {
                position != candidate
                    && self.amounts[position] == self.amounts[candidate]
                    && days_between(other, self.days[position]).abs() <= SIMILAR_AMOUNT_DAYS
            })
        });
        let known = self.chains.iter().flat_map(|chain| &chain.bookings);
        let known = known.filter(|(_, position)| self.amounts[*position] == self.amounts[candidate]).count();
        (quiet || again || known > 0).then_some(candidate)
    }
}

fn allowed_days(interval: i32, days: i64) -> i64 {
    if interval <= 3 {
        days
    } else {
        LONG_INTERVAL_DAYS
    }
}

// --- describing --------------------------------------------------------------------------------------------------------

fn stream(
    bookings: &[Booking],
    names: &[String],
    chain: Chain,
    known_until: &BTreeMap<i32, Day>,
    today: Day,
) -> Stream {
    let last_index = chain.last().1;
    let (first, last) = (&bookings[chain.first().1], &bookings[last_index]);
    let amounts: Vec<(Day, Money)> = chain
        .bookings
        .iter()
        .map(|(_, index)| (bookings[*index].day, Money(bookings[*index].amount.0.abs())))
        .collect();
    let (varies, usual_amount, changed) = describe_amounts(&amounts, chain.interval);
    let mut stream = Stream {
        account_id: last.account_id,
        incoming: last.amount > Money::ZERO,
        currency: last.currency.clone(),
        payee: names[last_index].clone(),
        interval_months: chain.interval,
        day: chain.day,
        early: chain.early,
        own_transfer: last.own_transfer,
        other_account: last.other_account,
        last_amount: Money(last.amount.0.abs()),
        usual_amount,
        varies,
        changed,
        first: first.day,
        last: last.day,
        bookings: chain.bookings,
        status: StreamStatus::Active,
        next: None,
        missing_since: None,
    };
    let known = known_until.get(&stream.account_id).copied().unwrap_or(today);
    let long = stream.interval_months > 3;
    let grace = stream.grace_days();
    let (next, following) = {
        let mut expected = stream.expected();
        (expected.next().unwrap_or(today), expected.next().unwrap_or(today))
    };
    if known > next.add_days(grace) {
        let end = if long { next.add_days(LONG_INTERVAL_END_DAYS) } else { following.add_days(grace) };
        stream.missing_since = Some(next);
        stream.status = if known > end { StreamStatus::Ended } else { StreamStatus::Late };
    }
    if stream.status != StreamStatus::Ended {
        // without newer bookings, a payment of the last days may only be on its way
        let from = if stream.status == StreamStatus::Active { today.add_days(-grace) } else { today };
        let next = stream.expected().find(|day| *day >= from);
        stream.next = next;
    }
    stream
}

/// Whether the amount varies, what to expect, and the last price change.
fn describe_amounts(amounts: &[(Day, Money)], interval: i32) -> (bool, Money, Option<(Money, Day)>) {
    let (last_day, last) = amounts[amounts.len() - 1];
    let changes = amounts.windows(2).filter(|pair| pair[0].1 != pair[1].1).count();
    // a yearly bill often costs a little more every time
    let varies = changes * 2 > amounts.len() - 1 && (interval <= 3 || changes >= 3);
    if varies {
        let year: Vec<f64> = amounts
            .iter()
            .filter(|(day, _)| *day > last_day.add_months(-12))
            .map(|(_, amount)| amount.cents())
            .collect();
        return (true, Money::from_cents(year.iter().sum::<f64>() / year.len() as f64), None);
    }

    // runs of equal amounts: first day, amount, count. An exception between two equal amounts is no change
    let mut runs: Vec<(Day, Money, usize)> = Vec::new();
    for (day, amount) in amounts {
        match runs.as_mut_slice() {
            [.., run] if run.1 == *amount => run.2 += 1,
            [.., before, exception] if before.1 == *amount && exception.2 == 1 => {
                before.2 += 1;
                runs.pop();
            }
            _ => runs.push((*day, *amount, 1)),
        }
    }
    match runs[..] {
        [.., before, now] if now.2 == 1 && before.2 >= 3 && ratio(before.1 .0, now.1 .0) > 1.5 => {
            (false, before.1, None)
        }
        [.., before, now] => (false, last, Some((before.1, now.0))),
        _ => (false, last, None),
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::planning::names::iban;

    fn day(text: &str) -> Day {
        text.parse().unwrap()
    }

    /// Bookings of one account: day, euros, payee.
    fn bookings(rows: impl IntoIterator<Item = (Day, f64, &'static str)>) -> Vec<Booking> {
        let mut bookings: Vec<Booking> = rows
            .into_iter()
            .map(|(day, euros, payee)| Booking {
                account_id: 1,
                day,
                amount: Money::from_euros(euros),
                currency: "EUR".to_string(),
                counterparty: Some(payee.to_string()),
                ..Default::default()
            })
            .collect();
        bookings.sort_by_key(|booking| booking.day);
        (1..).zip(&mut bookings).for_each(|(id, booking)| booking.id = id);
        bookings
    }

    fn rows(rows: &[(&str, f64)]) -> Vec<Booking> {
        bookings(rows.iter().map(|(date, euros)| (day(date), *euros, "Payee")))
    }

    fn found(bookings: &[Booking], today: &str) -> Vec<Stream> {
        streams(bookings, day(today))
    }

    /// The only stream, in short: interval, day, number of bookings, next expected day.
    fn only(bookings: &[Booking], today: &str) -> (i32, i32, usize, Option<Day>) {
        let found = found(bookings, today);
        assert_eq!(found.len(), 1, "{found:#?}");
        (found[0].interval_months, found[0].day, found[0].bookings.len(), found[0].next)
    }

    /// Small and repeatable, which is all that is needed here.
    struct Random(u64);

    impl Random {
        fn below(&mut self, limit: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) % limit
        }

        fn euros(&mut self, from: u64, to: u64) -> f64 {
            (from * 100 + self.below((to - from) * 100)) as f64 / 100.0
        }
    }

    // --- rhythm ---

    #[rstest]
    // the 15th is a Saturday in August 2026 and a Sunday in November
    #[case::weekend("2026-07-15 2026-08-17 2026-09-15 2026-10-15 2026-11-16", 1, 15, "2026-12-15")]
    // the last day of every month, 28 February included
    #[case::month_end("2026-11-02 2026-11-30 2026-12-31 2027-02-01 2027-03-01", 1, 31, "2027-03-31")]
    #[case::quarterly("2026-02-16 2026-05-15 2026-08-17 2026-11-16", 3, 15, "2027-02-15")]
    #[case::two_months("2026-05-05 2026-07-06 2026-09-07 2026-11-05", 2, 5, "2027-01-05")]
    #[case::half_year("2026-01-02 2026-07-01", 6, 1, "2027-01-04")]
    #[case::yearly("2024-06-11 2025-06-11 2026-06-11", 12, 11, "2027-06-11")]
    // 29 February 2024, which only comes back in 2028
    #[case::leap_day("2024-02-29 2025-02-28 2026-03-02", 12, 29, "2027-03-01")]
    #[case::new_year("2026-10-01 2026-11-02 2026-12-01", 1, 1, "2027-01-04")]
    // Good Friday and Easter Monday 2026
    #[case::easter("2026-02-03 2026-03-03 2026-04-07 2026-05-04", 1, 3, "2026-06-03")]
    fn finds_rhythm_and_day(#[case] days: &str, #[case] interval: i32, #[case] on: i32, #[case] next: &str) {
        let bookings = bookings(days.split(' ').map(|date| (day(date), -20.0, "Payee")));
        let last = bookings.last().unwrap().day.add_days(1).to_string();
        assert_eq!(only(&bookings, &last), (interval, on, bookings.len(), Some(day(next))));
    }

    /// Salaries come on the working day before, direct debits on the one after.
    #[test]
    fn knows_payments_before_a_weekend() {
        let days = ["2026-08-28", "2026-09-28", "2026-10-28", "2026-11-27", "2026-12-28", "2027-01-28", "2027-02-26"];
        let bookings = bookings(days.map(|date| (day(date), 3100.0, "Employer")));
        let found = found(&bookings, "2027-03-01");
        assert!(found[0].early && found[0].incoming);
        // the 28th is Easter Sunday, so the last working day is Thursday
        assert_eq!((found[0].day, found[0].next), (28, Some(day("2027-03-25"))));
    }

    #[test]
    fn a_due_date_repeats_on_the_right_day() {
        let bookings = rows(&[("2026-12-31", -9.0), ("2027-02-01", -9.0), ("2027-03-01", -9.0), ("2027-03-31", -9.0)]);
        assert_eq!(found(&bookings[..3], "2027-03-02")[0].due_date(), day("2027-01-31"));
        let leap = rows(&[("2024-02-29", -9.0), ("2025-02-28", -9.0), ("2026-03-02", -9.0)]);
        assert_eq!(found(&leap, "2026-03-03")[0].due_date(), day("2024-02-29"));
    }

    // --- several contracts, other bookings ---

    #[test]
    fn one_payee_can_have_several_contracts() {
        let months = || (1..=12).map(|month| format!("2026-{month:02}-05"));
        let mut all: Vec<_> = months().map(|date| (working_day(day(&date)), -12.5, "Insurer")).collect();
        all.extend(months().map(|date| (working_day(day(&date)), -31.0, "Insurer")));
        // and a third one that is yearly
        all.extend([(day("2025-12-01"), -88.2, "Insurer"), (day("2026-12-01"), -88.2, "Insurer")]);
        let found = found(&bookings(all), "2026-12-10");
        let mut short: Vec<_> = found.iter().map(|one| (one.last_amount.0, one.interval_months, one.day)).collect();
        short.sort_unstable();
        assert_eq!(short, [(1250, 1, 5), (3100, 1, 5), (8820, 12, 1)]);
    }

    /// Two people with the same subscription, or the same insurance for two cars.
    #[test]
    fn the_same_amount_twice_a_month_is_two_contracts() {
        let of =
            |on: u32| (1..=8).map(move |month| (working_day(day(&format!("2026-{month:02}-{on:02}"))), -9.99, "P"));
        let same_day = found(&bookings(of(4).chain(of(4))), "2026-08-10");
        assert_eq!(same_day.iter().map(|one| (one.interval_months, one.day)).collect::<Vec<_>>(), [(1, 4), (1, 4)]);
        let other_day = found(&bookings(of(4).chain(of(19))), "2026-08-25");
        assert_eq!(other_day.iter().map(|one| (one.interval_months, one.day)).collect::<Vec<_>>(), [(1, 19), (1, 4)]);
    }

    #[test]
    fn the_same_amount_to_two_payees_is_two_streams() {
        let months = |payee| (1..=6).map(move |month| (day(&format!("2026-{month:02}-10")), -15.0, payee));
        let found = found(&bookings(months("Stream One").chain(months("Cloud Two"))), "2026-06-15");
        let mut payees: Vec<_> = found.iter().map(|one| (one.payee.as_str(), one.bookings.len())).collect();
        payees.sort_unstable();
        assert_eq!(payees, [("Cloud Two", 6), ("Stream One", 6)]);
    }

    #[test]
    fn a_subscription_among_purchases_at_the_same_shop() {
        let mut random = Random(5);
        let mut all: Vec<_> =
            (0..90).map(|n| (day("2026-01-02").add_days(n * 4), -random.euros(8, 90), "Shop")).collect();
        all.extend((1..=12).map(|month| (working_day(day(&format!("2026-{month:02}-17"))), -7.99, "Shop")));
        let found = found(&bookings(all), "2026-12-30");
        assert_eq!(found.iter().map(|one| (one.last_amount.0, one.bookings.len())).collect::<Vec<_>>(), [(799, 12)]);
    }

    #[test]
    fn refunds_and_foreign_currency_are_apart() {
        let mut all = bookings((1..=6).map(|month| (day(&format!("2026-{month:02}-10")), -15.0, "Payee")));
        // the money back is no income that comes again, and dollars are not euros
        all.extend(rows(&[("2026-03-12", 15.0), ("2026-06-12", 15.0)]));
        all.extend(
            rows(&[("2026-04-10", -15.0), ("2026-05-11", -15.0), ("2026-06-10", -15.0)])
                .into_iter()
                .map(|one| Booking { currency: "USD".to_string(), ..one }),
        );
        all.sort_by_key(|booking| booking.day);
        let found = found(&all, "2026-06-20");
        let mut short: Vec<_> =
            found.iter().map(|one| (one.currency.as_str(), one.incoming, one.bookings.len())).collect();
        short.sort_unstable();
        assert_eq!(short, [("EUR", false, 6), ("USD", false, 3)]);
    }

    #[test]
    fn a_name_that_changes_is_the_same_payee() {
        let names = ["TONWELLE AB", "Tonwelle AB Stockholm", "Tonwelle", "Tonwelle 88123", "PAYPAL *TONWELLE"];
        let mut all =
            bookings((1..).zip(names).map(|(month, name)| (day(&format!("2026-{month:02}-20")), -11.99, name)));
        assert_eq!(only(&all, "2026-05-21").2, 5);
        // other names, but one account number
        let number = iban("DE09 0000 0000 0000 0000 01");
        for (booking, name) in all.iter_mut().zip(["A", "B One", "C Two", "D Three", "E Four"]) {
            (booking.counterparty, booking.iban) = (Some(name.to_string()), number.clone());
        }
        assert_eq!(only(&all, "2026-05-21").2, 5);
    }

    // --- amounts ---

    #[test]
    fn a_price_change_is_one_stream() {
        let price = |month| if month < 9 { -14.99 } else { -17.99 };
        let all =
            bookings((1..=12).map(|month| (working_day(day(&format!("2026-{month:02}-20"))), price(month), "Music")));
        let found = found(&all, "2026-12-27");
        assert_eq!(found.len(), 1, "{found:#?}");
        assert_eq!(found[0].changed, Some((Money(1499), day("2026-09-21"))));
        assert_eq!((found[0].usual_amount, found[0].varies), (Money(1799), false));
    }

    #[test]
    fn the_first_booking_after_a_price_change_belongs_to_it() {
        let price = |month| if month < 12 { -14.99 } else { -17.99 };
        let all =
            bookings((1..=12).map(|month| (working_day(day(&format!("2026-{month:02}-20"))), price(month), "Music")));
        let found = found(&all, "2026-12-27");
        assert_eq!((found[0].bookings.len(), found[0].last_amount), (12, Money(1799)));
        assert_eq!(found[0].changed, Some((Money(1499), day("2026-12-21"))));
    }

    /// Every month the same transfer, twice with another amount, among many others to the same account.
    #[rstest]
    #[case::text_of_its_own("Salary split", "", Some("2026-11-26"), 7)]
    #[case::same_text_for_all("Transfer", "Transfer", None, 5)]
    fn the_text_shows_what_belongs_together(
        #[case] text: &str,
        #[case] other_text: &str,
        #[case] last: Option<&str>,
        #[case] count: usize,
    ) {
        let months = ["2026-05-26", "2026-06-26", "2026-07-27", "2026-08-26", "2026-09-28"];
        let mut all: Vec<_> = months.map(|date| (day(date), -1500.0, "Me")).to_vec();
        all.extend([(day("2026-10-26"), -1520.0, "Me"), (day("2026-11-26"), -1516.0, "Me")]);
        let mut random = Random(7);
        for month in 4..=11 {
            for date in [3, 9, 14, 20, 24] {
                all.push((day(&format!("2026-{month:02}-{date:02}")), -random.euros(20, 1400), "Me"));
            }
        }
        let mut bookings = bookings(all);
        for booking in &mut bookings {
            let is_split = booking.amount <= Money::from_euros(-1500.0);
            booking.text = if is_split { format!("{text} {}", booking.day) } else { other_text.to_string() };
        }
        let found = found(&bookings, "2026-12-01");
        let split = found.iter().find(|stream| stream.last_amount >= Money::from_euros(1500.0)).unwrap();
        assert_eq!(split.bookings.len(), count);
        assert_eq!(split.status == StreamStatus::Active, last.is_some());
        assert!(last.is_none_or(|last| split.last == day(last)));
    }

    #[test]
    fn a_single_bonus_changes_nothing() {
        let amount = |month| if month == 11 { 5600.0 } else { 3100.0 };
        let all = bookings(
            (1..=12).map(|month| (working_day(day(&format!("2026-{month:02}-25"))), amount(month), "Employer")),
        );
        let found = found(&all, "2026-12-30");
        assert_eq!((found[0].bookings.len(), found[0].usual_amount, found[0].changed), (12, Money(310000), None));
    }

    #[test]
    fn varying_amounts_are_averaged() {
        let amounts = [41.2, 38.7, 44.1, 52.0, 39.9, 40.4, 47.3, 43.0];
        let all =
            bookings((1..).zip(amounts).map(|(month, euros)| (day(&format!("2026-{month:02}-12")), -euros, "Phone")));
        let found = found(&all, "2026-08-20");
        assert!(found.len() == 1 && found[0].varies, "{found:#?}");
        assert_eq!((found[0].usual_amount, found[0].last_amount), (Money(4333), Money(4300)));
    }

    // --- what is missing ---

    #[rstest]
    #[case::only_two("2026-10-05 2026-11-05")]
    #[case::once("2026-10-05")]
    #[case::irregular("2026-01-05 2026-02-19 2026-03-02 2026-05-28 2026-06-11 2026-10-08")]
    fn what_is_no_rhythm_is_not_found(#[case] days: &str) {
        let bookings = bookings(days.split(' ').map(|date| (day(date), -20.0, "Payee")));
        assert_eq!(found(&bookings, "2026-11-10"), []);
    }

    #[test]
    fn one_month_can_be_missing() {
        let months = (1..=10).filter(|month| *month != 6);
        let all = bookings(months.map(|month| (day(&format!("2026-{month:02}-12")), -30.0, "Club")));
        assert_eq!(only(&all, "2026-10-13"), (1, 12, 9, Some(day("2026-11-12"))));
    }

    /// The account has other bookings until `known`.
    #[rstest]
    #[case::just_booked("2026-06-15", "2026-06-15", StreamStatus::Active, Some("2026-07-10"), None)]
    #[case::some_days_late("2026-07-14", "2026-07-14", StreamStatus::Active, Some("2026-07-10"), None)]
    #[case::late("2026-07-20", "2026-07-20", StreamStatus::Late, Some("2026-08-10"), Some("2026-07-10"))]
    #[case::ended("2026-08-20", "2026-08-20", StreamStatus::Ended, None, Some("2026-07-10"))]
    // nobody knows what was booked since June, so nothing is missing
    #[case::old_data("2026-06-15", "2026-09-01", StreamStatus::Active, Some("2026-09-10"), None)]
    fn is_judged_by_the_last_known_day(
        #[case] known: &str,
        #[case] today: &str,
        #[case] status: StreamStatus,
        #[case] next: Option<&str>,
        #[case] missing: Option<&str>,
    ) {
        let mut all: Vec<_> = (1..=6).map(|month| (day(&format!("2026-{month:02}-10")), -30.0, "Club")).collect();
        all.push((day(known), -3.5, "Bakery"));
        let found = found(&bookings(all), today);
        assert_eq!((found[0].status, found[0].next), (status, next.map(day)));
        assert_eq!(found[0].missing_since, missing.map(day));
    }

    #[test]
    fn a_yearly_bill_gets_more_time() {
        let all = [("2024-03-01", -60.0), ("2025-03-03", -62.4)];
        let until = |known: &str| {
            let other = (day(known), -3.5, "Bakery");
            let all = all.iter().map(|(date, euros)| (day(date), *euros, "Insurer")).chain([other]);
            streams(&bookings(all), day(known))[0].clone()
        };
        assert_eq!(until("2026-03-10").status, StreamStatus::Active);
        assert_eq!(until("2026-03-20").status, StreamStatus::Late);
        assert_eq!(until("2026-06-20").status, StreamStatus::Ended);
    }

    // --- generated ---

    /// Any day, any interval, booked before or after a weekend: found as one stream with the right rhythm and next day.
    #[test]
    fn generated_streams_are_found() {
        let mut wrong = Vec::new();
        for interval in INTERVALS {
            for on in 1..=31 {
                for (start, early) in (0..12).flat_map(|start| [(start, false), (start, true)]) {
                    let first = day("2022-01-01").month().add(start);
                    let count = if interval <= 3 { 36 / interval } else { 72 / interval };
                    let on_day = |n: i32| moved(first.add(n * interval).day(on), early);
                    let all = bookings((0..count).map(|n| (on_day(n), -25.0, "Payee")));
                    let today = on_day(count - 1);
                    let found = streams(&all, today);
                    let next = on_day(count);
                    let off = |stream: &Stream| days_between(next, stream.next.unwrap()).abs();
                    // with few bookings, several days explain all of them
                    let allowed = if interval <= 2 { 0 } else { 3 };
                    if found.len() != 1 || found[0].interval_months != interval || off(&found[0]) > allowed {
                        let short: Vec<_> = found.iter().map(|one| (one.interval_months, one.day, one.next)).collect();
                        wrong.push((interval, on, start, early, next, short));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{}: {:?}", wrong.len(), &wrong[..wrong.len().min(8)]);
    }

    /// The same with a booking a day or two late now and then, a price that rises, and a month that is missing.
    #[test]
    fn generated_streams_with_noise_are_found() {
        let mut random = Random(1);
        let (mut wrong, mut too_many) = (Vec::new(), 0);
        for round in 0..400 {
            let interval = [1, 1, 2, 3][random.below(4) as usize];
            let on = 1 + random.below(31) as i32;
            let count = 24 / interval;
            let first = day("2024-01-01").month().add(random.below(12) as i32);
            let missing = 1 + random.below(count as u64 - 3) as i32;
            let (price, rises) = (random.euros(5, 80), random.below(count as u64) as i32);
            let mut all = Vec::new();
            for n in (0..count).filter(|n| *n != missing) {
                let late = if random.below(6) == 0 { random.below(3) as i64 } else { 0 };
                let amount = if n < rises { price } else { (price * 110.0).round() / 100.0 };
                all.push((working_day(first.add(n * interval).day(on).add_days(late)), -amount, "Payee"));
            }
            let today = all[all.len() - 1].0;
            // other bookings of the same payee
            for _ in 0..random.below(3) {
                all.push((today.add_days(-(random.below(600) as i64)), -random.euros(1, 300), "Payee"));
            }
            let found = streams(&bookings(all), today);
            let next = working_day(first.add(count * interval).day(on));
            let right = found
                .iter()
                .any(|one| one.interval_months == interval && days_between(next, one.next.unwrap_or(today)).abs() <= 3);
            if !right {
                wrong.push((round, interval, on, next, found.len()));
            }
            too_many += usize::from(found.len() > 1);
        }
        assert!(wrong.is_empty(), "{wrong:?}");
        // two of the other bookings can lie a year apart by chance
        assert!(too_many <= 2, "{too_many}");
    }

    /// Shops: whatever the rhythm of the purchases, they are no contract. Chance makes a few of them look like one.
    #[test]
    fn purchases_are_no_streams() {
        for (whole_euros, at_most) in [(false, 2), (true, 12)] {
            let mut wrong = Vec::new();
            for every in [1, 3, 7, 10, 14, 20, 30, 45, 60] {
                for seed in 0..20 {
                    let mut random = Random(seed * 1000 + every);
                    let mut date = day("2025-01-02");
                    let mut all = Vec::new();
                    while date < day("2026-12-31") {
                        let euros = if whole_euros { random.euros(5, 40).round() } else { random.euros(5, 90) };
                        all.push((date, -euros, "Shop"));
                        date = date.add_days(1 + random.below(2 * every) as i64);
                    }
                    let found = streams(&bookings(all), day("2026-12-31"));
                    wrong.extend(found.iter().map(|one| (every, one.interval_months, one.bookings.len())));
                }
            }
            assert!(wrong.len() <= at_most, "of 180 with whole euros {whole_euros}: {wrong:?}");
        }
    }
}
