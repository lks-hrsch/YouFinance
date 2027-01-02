//! How much has to be on the account for bills.
//!
//! Every item pays for itself. What has to be there is what leaves the account up to a due date, minus what still comes in
//! before: my monthly share with every refill, and what the others pay back. The due date that needs the most decides. So
//! the target is the smallest balance with which every bill can be paid while the monthly share keeps coming in.
//!
//! Mostly the next bill decides: before the next refill it needs its full amount, later what should have been saved by now.
//! But a later one can need more, for example after a price rise that is known today, or if a weekend moves the next bill
//! to the day of a refill and the one after that not. So all bills of many years count, see [`YEARS`].
//!
//! Due dates come from the plan, or else from the bookings (see `matching`). Where an item has bookings, they decide which
//! bills are open: one that is booked is paid, also if it came early, and one that is due but not booked still has to be
//! paid. Without bookings, bills before the day asked for count as paid, and bills due on that day are still open.
//! Refills on that day, and what the others owe for earlier bills, count as received: if it is late, the balance is short,
//! not the target.

use chrono::{
    Datelike,
    Days,
    NaiveDate,
    Weekday,
};

use super::{
    budget::{
        due_dates,
        monthly_share,
    },
    matching::*,
    model::*,
    plan::*,
    types::*,
    views::*,
};

/// Days back in which a bill can still matter: the others pay up to 366 days later, and banks close for some days.
const LOOK_BACK: i64 = 366 + 14;

/// Years of bills that count after the last known change of an item. After 28 years, every date has fallen on every
/// weekday; what comes later could only differ by a rare date of Easter.
const YEARS: i32 = 28;

/// What has to be on the account for bills on a day. An item that starts after the next refill does not count yet; one
/// that only pauses does.
pub fn reserve_target(plan: &Plan, date: Day) -> ReserveView {
    let settings = &plan.settings;
    let mut missing = missing_settings(plan);
    let mut needs: Vec<(f64, ReserveItem)> = Vec::new();
    let next_refill = settings.refill_day.and_then(|refill_day| refills(refill_day, date).next());

    let items: Vec<_> = plan.items.iter().map(|item| completed(plan, item)).collect();
    if let (Some(refill_day), Some(next_refill)) = (settings.refill_day, next_refill) {
        for versions in items_on_account(plan, &items) {
            let Some(current) = versions.iter().position(|version| !is_over(version, date)) else {
                continue;
            };
            if versions[0].valid_from.is_some_and(|start| start > next_refill) {
                continue;
            }
            let gaps: Vec<_> = versions[current..].iter().flat_map(|version| missing_details(plan, version)).collect();
            if gaps.is_empty() {
                let current = version_on(&versions, date).unwrap_or(versions[current]);
                let bills = bills(plan, &versions, date);
                needs.extend(need(&bills, &versions, current, date, refill_day, next_refill).map(|(cents, item)| {
                    (cents, ReserveItem { due_from_transactions: is_due_by_bookings(plan, item.id), ..item })
                }));
            } else {
                missing.extend(gaps);
            }
        }
    }

    needs.sort_by_key(|(_, item)| item.due);
    let at_least = Money::from_cents(needs.iter().map(|(cents, _)| cents).sum());
    let target = missing.is_empty().then_some(at_least);
    let account = settings.reserve_account.as_deref().and_then(|name| plan.account_named(name));
    let balance = account.and_then(|account| account.balance_on(date));
    ReserveView {
        date,
        account: settings.reserve_account.clone(),
        pots: settings.reserve_pots.clone(),
        next_refill,
        target,
        at_least,
        missing,
        balance: balance.map(|balance| balance.amount),
        balance_date: balance.map(|balance| balance.date),
        difference: balance.map(|balance| balance.amount - at_least),
        items: needs.into_iter().map(|(_, item)| item).collect(),
    }
}

/// Bills up to a day that are still to be paid, in order of their date: also overdue ones, but not what is booked already.
/// Dates are not moved to a working day.
pub fn upcoming_payments(plan: &Plan, to: Day) -> Vec<UpcomingPayment> {
    let bills = plan
        .items
        .iter()
        .filter(|item| item.kind != ItemKind::Income && item.paid_by.is_none() && item.interval_months > 1)
        .map(|item| completed(plan, item));
    let mut payments: Vec<_> = bills
        .flat_map(|item| {
            let payments = open_dates(plan, &item).take_while(|due| *due <= to).map(|date| UpcomingPayment {
                id: item.id,
                name: item.name.clone(),
                date,
                due_from_transactions: is_due_by_bookings(plan, item.id),
                amount: Money::from_cents(outflow(&item)),
            });
            payments.collect::<Vec<_>>()
        })
        .collect();
    payments.sort_by_key(|payment| payment.date);
    payments
}

// --- one item ----------------------------------------------------------------------------------------------------------

/// Items paid from the account, each with all its versions, oldest first.
fn items_on_account<'a>(plan: &Plan, items: &'a [Row<BudgetItem>]) -> Vec<Vec<&'a Row<BudgetItem>>> {
    let in_pot = |item: &BudgetItem| {
        item.pot.as_deref().is_some_and(|pot| plan.settings.reserve_pots.iter().any(|name| same_name(name, pot)))
    };
    let mut entries: Vec<_> = items
        .iter()
        .filter(|item| item.kind != ItemKind::Income && item.paid_by.is_none() && item.amount > Money::ZERO)
        .filter(|item| in_pot(item))
        .collect();
    entries.sort_by_key(|item| item.valid_from);

    let mut items: Vec<Vec<&Row<BudgetItem>>> = Vec::new();
    for entry in entries {
        let follows = |last: &Row<BudgetItem>| {
            same_name(&last.name, &entry.name)
                && last.pot.as_deref().zip(entry.pot.as_deref()).is_some_and(|(a, b)| same_name(a, b))
                && last.valid_to.zip(entry.valid_from).is_some_and(|(end, start)| end < start)
        };
        match items.iter_mut().find(|versions| versions.last().is_some_and(|last| follows(last))) {
            Some(versions) => versions.push(entry),
            None => items.push(vec![entry]),
        }
    }
    items
}

/// Also its last bill has been booked.
fn is_over(version: &BudgetItem, date: Day) -> bool {
    version.valid_to.is_some_and(|end| working_day(end) < date)
}

fn version_on<'a>(versions: &[&'a Row<BudgetItem>], day: Day) -> Option<&'a Row<BudgetItem>> {
    let applies = |version: &BudgetItem| {
        version.valid_from.is_none_or(|from| from <= day) && version.valid_to.is_none_or(|to| day <= to)
    };
    versions.iter().copied().find(|version| applies(version))
}

/// What leaves my account with every bill, in cents.
pub(super) fn outflow(item: &BudgetItem) -> f64 {
    if item.debit == Some(Debit::Full) {
        item.amount.cents()
    } else {
        item.amount.cents() / item.split_by
    }
}

struct Bill {
    /// When the bank books it
    date: Day,
    /// Still has to be paid
    open: bool,
    outflow: f64,
    /// When the others pay their part, and how much. Several times if they pay a share of it every month
    others: Vec<(Day, f64)>,
}

/// Bills that matter for the target: past ones the others may still have to pay for, and the open ones, oldest first.
fn bills(plan: &Plan, versions: &[&Row<BudgetItem>], date: Day) -> Vec<Bill> {
    let last_change = versions.iter().filter_map(|version| version.valid_from).fold(date, Day::max);
    let end = last_change.add_months(12 * YEARS);
    let mut bills: Vec<Bill> = Vec::new();
    for version in versions {
        for due in due_dates(version, date.add_days(-LOOK_BACK)) {
            // even if it takes longer than that, one bill after the last change counts
            if due > end && bills.last().is_some_and(|bill| bill.date >= last_change) {
                break;
            }
            let booked_on = working_day(due);
            let open = match bill_state(plan, version, due, date) {
                BillState::Booked => false,
                // on a later day, it will have been paid
                BillState::Open if date <= plan.today => true,
                _ => booked_on >= date,
            };
            let outflow = outflow(version);
            let others = outflow - version.amount.cents() / version.split_by;
            // the others pay after the bill, also if it is late
            let paid_on = if open { booked_on.max(date) } else { booked_on };
            let parts = parts_of_the_others(plan, version);
            let days_after = version.others_pay_days_after.filter(|_| others > 0.0);
            let others = days_after.into_iter().flat_map(|days| {
                let part = move |n| (working_day(paid_on.add_months(n).add_days(days.into())), others / f64::from(parts));
                (0..parts).map(part)
            });
            let others = others.collect();
            bills.push(Bill { date: booked_on, open, outflow, others });
        }
    }
    bills
}

/// What has to be there for one item, unrounded and as shown. `None` if no bill is left.
fn need(
    bills: &[Bill],
    versions: &[&Row<BudgetItem>],
    current: &Row<BudgetItem>,
    date: Day,
    refill_day: i32,
    next_refill: Day,
) -> Option<(f64, ReserveItem)> {
    let mut repayments: Vec<(Day, f64)> =
        bills.iter().flat_map(|bill| bill.others.iter().filter(|(day, _)| *day > date || bill.open)).copied().collect();
    repayments.sort_by_key(|(day, _)| *day);
    let mut repayments = repayments.into_iter().peekable();
    let mut refills = refills(refill_day, date).peekable();

    // running sums from bill to bill; `need` is kept apart because it stays small and therefore exact
    let (mut need, mut outflow, mut others, mut refills_before_due) = (0.0, 0.0, 0.0, 0);
    let mut most: Option<(f64, ReserveItem)> = None;
    for bill in bills.iter().filter(|bill| bill.open) {
        while let Some(refill) = refills.next_if(|refill| *refill <= bill.date) {
            if let Some(version) = version_on(versions, refill) {
                need -= monthly_share(version);
                refills_before_due += 1;
            }
        }
        while let Some((_, cents)) = repayments.next_if(|(day, _)| *day < bill.date) {
            need -= cents;
            others += cents;
        }
        need += bill.outflow;
        outflow += bill.outflow;
        // the earliest of equal ones decides, whatever the last digits say
        let target = need.max(0.0);
        if most.as_ref().is_none_or(|(most, _)| target > most + 1e-4) {
            let item = ReserveItem {
                id: current.id,
                name: current.name.clone(),
                target: Money::from_cents(target),
                due: bill.date,
                due_from_transactions: false,
                outflow: Money::from_cents(outflow),
                monthly_share: Money::from_cents(
                    version_on(versions, next_refill).map_or(0.0, |version| monthly_share(version)),
                ),
                refills_before_due,
                paid_by_others_before: Money::from_cents(others),
            };
            most = Some((target, item));
        }
    }
    most
}

// --- what is missing ---------------------------------------------------------------------------------------------------

fn missing_settings(plan: &Plan) -> Vec<ReserveGap> {
    let settings = &plan.settings;
    let mut missing = Vec::new();
    let mut ask = |name: &str, problem: String| {
        missing.push(ReserveGap { id: None, name: name.to_string(), problem });
    };
    match &settings.reserve_account {
        None => ask("Account", "Which account are the bills paid from? (reserve_account)".to_string()),
        Some(name) if plan.account_named(name).is_none() => {
            ask("Account", format!("There is no account '{name}'. (reserve_account)"));
        }
        Some(_) => {}
    }
    if settings.reserve_pots.is_empty() {
        ask("Pots", "Which pots are on that account? (reserve_pots)".to_string());
    }
    for name in &settings.reserve_pots {
        let used = plan.items.iter().filter_map(|item| item.pot.as_deref()).any(|pot| same_name(pot, name));
        if !used && plan.pot(name).is_none() {
            ask("Pots", format!("There is no pot '{name}'. (reserve_pots)"));
        }
    }
    if settings.refill_day.is_none() {
        ask("Refill day", "On which day of the month are the pots filled? (refill_day)".to_string());
    }
    missing
}

fn missing_details(plan: &Plan, item: &Row<BudgetItem>) -> Vec<ReserveGap> {
    let split = item.split_by > 1.0;
    let ask_for_date = if plan.bookings.is_empty() {
        "When is it due? (due_date)"
    } else {
        "When is it due? The transactions do not show it for certain (payee to find it there, or due_date)"
    };
    let ask_for_days = if plan.bookings.is_empty() {
        "How many days after the due date do the others pay their share? (others_pay_days_after)"
    } else {
        "How many days after the due date do the others pay their share? No transaction shows it (others_pay_days_after)"
    };
    [
        (item.due_date.is_none(), ask_for_date),
        (split && item.debit.is_none(), "Does the full bill leave the account, or only my share? (debit)"),
        (
            split && item.debit == Some(Debit::Full) && item.others_pay_days_after.is_none(),
            ask_for_days,
        ),
    ]
    .into_iter()
    .filter(|(missing, _)| *missing)
    .map(|(_, problem)| ReserveGap { id: Some(item.id), name: item.name.clone(), problem: problem.to_string() })
    .collect()
}

// --- bank calendar -----------------------------------------------------------------------------------------------------

/// Refills after a day, in order.
fn refills(refill_day: i32, after: Day) -> impl Iterator<Item = Day> {
    // last month's refill can be moved into this month
    (-1..).map(move |n| working_day(after.month().add(n).day(refill_day))).filter(move |refill| *refill > after)
}

/// The day itself, or the next one on which banks book: Monday to Friday except TARGET holidays.
pub(super) fn working_day(day: Day) -> Day {
    let mut date = day.0;
    while !is_working_day(date) {
        date = date + Days::new(1);
    }
    Day(date)
}

/// The day itself, or the last one before it on which banks book.
pub(super) fn working_day_before(day: Day) -> Day {
    let mut date = day.0;
    while !is_working_day(date) {
        date = date - Days::new(1);
    }
    Day(date)
}

fn is_working_day(date: NaiveDate) -> bool {
    !matches!(date.weekday(), Weekday::Sat | Weekday::Sun) && !is_target_holiday(date)
}

fn is_target_holiday(date: NaiveDate) -> bool {
    matches!((date.month(), date.day()), (1, 1) | (5, 1) | (12, 25) | (12, 26))
        // Good Friday and Easter Monday
        || matches!(date.month(), 3..=5)
            && easter_sunday(date.year())
                .is_some_and(|easter| date == easter - Days::new(2) || date == easter + Days::new(1))
}

/// Gregorian calendar, after Meeus, Jones and Butcher.
fn easter_sunday(year: i32) -> Option<NaiveDate> {
    let (a, b, c) = (year % 19, year / 100, year % 100);
    let h = (19 * a + b - b / 4 - (b - (b + 8) / 25 + 1) / 3 + 15) % 30;
    let l = (32 + 2 * (b % 4) + 2 * (c / 4) - h - c % 4) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let days = h + l - 7 * m + 114;
    NaiveDate::from_ymd_opt(year, (days / 31) as u32, (days % 31 + 1) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> Day {
        text.parse().unwrap()
    }

    fn euros(euros: f64) -> Money {
        Money::from_euros(euros)
    }

    /// 120 a year, so 10 a month.
    fn yearly(due: &str) -> BudgetItem {
        BudgetItem {
            name: "Insurance".to_string(),
            cost_type: Some(CostType::Security),
            amount: euros(120.0),
            interval_months: 12,
            due_date: Some(day(due)),
            pot: Some("Bills".to_string()),
            ..Default::default()
        }
    }

    fn split(due: &str, others_pay_days_after: i32) -> BudgetItem {
        BudgetItem {
            split_by: 2.0,
            debit: Some(Debit::Full),
            others_pay_days_after: Some(others_pay_days_after),
            ..yearly(due)
        }
    }

    /// Filled on the 1st.
    fn plan(items: impl IntoIterator<Item = BudgetItem>) -> Plan {
        let balance = Balance { date: day("2027-01-31"), amount: euros(100.0), source: "manual".to_string() };
        let account = Account { name: "Bills account".to_string(), balances: vec![balance], ..Default::default() };
        Plan {
            items: (1..).zip(items).map(Row::from).collect(),
            accounts: vec![Row { id: 1, data: account }],
            settings: Settings {
                reserve_account: Some("Bills account".to_string()),
                reserve_pots: vec!["bills".to_string()],
                refill_day: Some(1),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    fn target(plan: &Plan, date: &str) -> Money {
        reserve_target(plan, day(date)).target.unwrap()
    }

    #[test]
    fn a_bill_before_the_next_refill_needs_its_full_amount() {
        let view = reserve_target(&plan([yearly("2026-02-25")]), day("2027-02-10"));
        assert_eq!(view.next_refill, Some(day("2027-03-01")));
        assert_eq!(view.target, Some(euros(120.0)));
        assert_eq!((view.items[0].due, view.items[0].refills_before_due), (day("2027-02-25"), 0));
    }

    #[test]
    fn a_later_bill_needs_what_should_be_saved_by_now() {
        // March, April, May and June still bring 10 each
        let view = reserve_target(&plan([yearly("2026-06-15")]), day("2027-02-10"));
        assert_eq!(view.target, Some(euros(80.0)));
        assert_eq!(view.items[0].refills_before_due, 4);
        assert_eq!(view.items[0].monthly_share, euros(10.0));
    }

    #[test]
    fn a_refill_on_the_due_day_comes_in_time() {
        let plan = plan([yearly("2026-03-01")]);
        assert_eq!(target(&plan, "2027-02-28"), euros(110.0));
        // on the day itself the refill is done and the bill still open
        assert_eq!(target(&plan, "2027-03-01"), euros(120.0));
    }

    #[test]
    fn a_bill_is_open_on_its_day_and_paid_the_day_after() {
        let plan = plan([yearly("2026-03-10")]);
        assert_eq!(target(&plan, "2027-03-10"), euros(120.0));
        assert_eq!(target(&plan, "2027-03-11"), Money::ZERO);
    }

    #[test]
    fn banks_do_not_book_on_weekends_and_holidays() {
        for (date, booked) in [
            ("2027-01-01", "2027-01-04"), // New Year, then a weekend
            ("2027-03-25", "2027-03-25"),
            ("2027-03-26", "2027-03-30"), // Good Friday to Easter Monday
            ("2027-05-01", "2027-05-03"),
            ("2026-12-25", "2026-12-28"),
            ("2024-03-29", "2024-04-02"), // Easter in another year
            ("2027-05-06", "2027-05-06"), // Ascension Day is a working day for banks
        ] {
            assert_eq!(working_day(day(date)), day(booked), "{date}");
        }
    }

    #[test]
    fn a_bill_moved_by_easter_is_open_until_it_is_booked() {
        let plan = plan([yearly("2026-03-26")]);
        let view = reserve_target(&plan, day("2027-03-30"));
        assert_eq!((view.items[0].due, view.target), (day("2027-03-30"), Some(euros(120.0))));
        assert_eq!(target(&plan, "2027-03-31"), Money::ZERO);
    }

    #[test]
    fn refills_at_the_end_of_the_month_can_move_into_the_next() {
        let refills: Vec<_> = refills(31, day("2027-01-31")).take(3).collect();
        assert_eq!(refills, [day("2027-02-01"), day("2027-03-01"), day("2027-03-31")]);
    }

    #[test]
    fn an_ended_item_counts_until_its_last_bill_is_booked() {
        // due on Sunday the 28th, booked on Monday
        let item = BudgetItem { valid_to: Some(day("2027-02-28")), ..yearly("2026-02-28") };
        assert_eq!(target(&plan([item.clone()]), "2027-03-01"), euros(120.0));
        assert!(reserve_target(&plan([item]), day("2027-03-02")).items.is_empty());
    }

    #[test]
    fn what_the_others_pay_back_later_has_to_be_there_first() {
        let plan = plan([split("2026-03-10", 10)]);
        assert_eq!(target(&plan, "2027-03-05"), euros(120.0));
        // bill paid, their 60 arrive on Monday the 22nd: nothing has to be there yet
        let view = reserve_target(&plan, day("2027-03-21"));
        assert_eq!(view.target, Some(Money::ZERO));
        assert_eq!(view.items[0].paid_by_others_before, euros(60.0));
        // from then on their 60 wait for the next bill
        assert_eq!(target(&plan, "2027-03-22"), euros(60.0));
    }

    #[test]
    fn a_repayment_that_comes_too_late_for_a_later_bill_is_covered_now() {
        let plan = plan([BudgetItem { amount: euros(670.24), interval_months: 1, ..split("2026-02-15", 30) }]);
        // The bill of the 15th of April can be paid: one refill, and March's repayment on the 14th. The next one is booked
        // on Monday the 17th of May, the same day as April's repayment.
        let view = reserve_target(&plan, day("2027-03-22"));
        assert_eq!((view.target, view.items[0].due), (Some(euros(335.12)), day("2027-05-17")));
        assert_eq!(view.items[0].outflow, euros(1340.48));
        assert_eq!(view.items[0].paid_by_others_before, euros(335.12));
    }

    #[test]
    fn others_who_pay_on_the_day_of_the_next_bill_are_too_late() {
        let quarterly = |days| BudgetItem { interval_months: 3, ..split("2027-02-10", days) };
        // the next bill is due on Monday the 10th of May; 88 days after this one is the Sunday before
        assert_eq!(target(&plan([quarterly(86)]), "2027-02-11"), Money::ZERO);
        assert_eq!(target(&plan([quarterly(88)]), "2027-02-11"), euros(60.0));
    }

    #[test]
    fn if_only_my_share_is_debited_the_others_do_not_matter() {
        let item = BudgetItem { debit: Some(Debit::Share), others_pay_days_after: None, ..split("2026-02-25", 0) };
        assert_eq!(target(&plan([item]), "2027-02-10"), euros(60.0));
    }

    #[test]
    fn versions_of_an_item_belong_together() {
        let old = BudgetItem { valid_to: Some(day("2027-06-30")), ..yearly("2026-09-10") };
        let new = BudgetItem { amount: euros(180.0), valid_from: Some(day("2027-07-01")), ..yearly("2026-09-10") };
        let plan = plan([new, old]);
        // 180 minus June at 10 and July, August and September at 15
        let view = reserve_target(&plan, day("2027-05-10"));
        assert_eq!(view.target, Some(euros(125.0)));
        assert_eq!(view.items.len(), 1);
        assert_eq!((view.items[0].id, view.items[0].monthly_share), (2, euros(10.0)));
        assert_eq!(reserve_target(&plan, day("2027-07-01")).items[0].id, 1);
    }

    #[test]
    fn the_bill_that_needs_the_most_decides() {
        let monthly = |amount, from: Option<&str>, to: Option<&str>| BudgetItem {
            amount: euros(amount),
            interval_months: 1,
            valid_from: from.map(day),
            valid_to: to.map(day),
            ..yearly("2027-01-05")
        };
        let mut plan = plan([monthly(30.0, None, Some("2027-02-28")), monthly(50.0, Some("2027-03-01"), None)]);
        plan.settings.refill_day = Some(15);
        // 30 on the 5th of February, then 50 on the 5th of March with only 30 coming in between
        let view = reserve_target(&plan, day("2027-01-20"));
        assert_eq!((view.target, view.items[0].due), (Some(euros(50.0)), day("2027-03-05")));
        assert_eq!(view.items[0].outflow, euros(80.0));
    }

    #[test]
    fn a_price_rise_known_today_is_saved_for() {
        let old = BudgetItem { valid_to: Some(day("2027-12-31")), ..yearly("2026-06-10") };
        let new = BudgetItem { amount: euros(240.0), valid_from: Some(day("2028-01-01")), ..yearly("2026-06-10") };
        // June 2027 needs 110. June 2028 needs 120 + 240, and only 7 * 10 + 6 * 20 come in until then.
        let view = reserve_target(&plan([old, new]), day("2027-05-15"));
        assert_eq!((view.target, view.items[0].due), (Some(euros(170.0)), day("2028-06-12")));
    }

    #[test]
    fn a_refill_is_not_always_as_lucky_as_next_time() {
        let mut plan = plan([BudgetItem { amount: euros(360.0), interval_months: 3, ..yearly("2027-12-05") }]);
        plan.settings.refill_day = Some(6);
        // In March the 5th is a Sunday, so bill and refill are booked together. In June the refill comes a day too late.
        let view = reserve_target(&plan, day("2028-01-12"));
        assert_eq!((view.target, view.items[0].due), (Some(euros(240.0)), day("2028-06-05")));
    }

    #[test]
    fn a_bill_after_a_pause_is_saved_for_all_the_time() {
        let old = BudgetItem { valid_to: Some(day("2027-06-30")), ..yearly("2026-03-10") };
        let new = BudgetItem { valid_from: Some(day("2027-10-01")), ..yearly("2026-03-10") };
        let plan = plan([old, new]);
        // the refills from October to March bring 60 of the 120
        assert_eq!(target(&plan, "2027-07-15"), euros(60.0));
        assert_eq!(target(&plan, "2027-10-01"), euros(70.0));
    }

    #[test]
    fn what_the_others_pay_for_an_open_bill_is_never_there_yet() {
        let plan = plan([BudgetItem { interval_months: 1, ..split("2027-02-10", 0) }]);
        // 120 leave today and their 60 come back today; the next bill is covered by them and the refill
        assert_eq!(target(&plan, "2027-02-10"), euros(120.0));
    }

    #[test]
    fn only_my_items_in_these_pots_count() {
        let item = || yearly("2026-02-25");
        let plan = plan([
            BudgetItem { kind: ItemKind::Income, ..item() },
            BudgetItem { paid_by: Some("employer".to_string()), ..item() },
            BudgetItem { pot: Some("Cat".to_string()), ..item() },
            BudgetItem { pot: None, ..item() },
            BudgetItem { valid_to: Some(day("2026-12-31")), due_date: None, ..item() },
            BudgetItem { name: "New".to_string(), valid_from: Some(day("2027-03-02")), due_date: None, ..item() },
            BudgetItem { kind: ItemKind::Saving, pot: Some(" BILLS ".to_string()), ..item() },
        ]);
        let view = reserve_target(&plan, day("2027-02-10"));
        assert_eq!(view.items.iter().map(|item| item.id).collect::<Vec<_>>(), [7]);
        assert_eq!(view.target, Some(euros(120.0)));
    }

    #[test]
    fn a_new_item_counts_if_it_starts_before_the_next_refill() {
        let item = BudgetItem { valid_from: Some(day("2027-02-15")), ..yearly("2027-02-20") };
        assert!(reserve_target(&plan([item.clone()]), day("2027-01-20")).items.is_empty());
        assert_eq!(target(&plan([item]), "2027-02-01"), euros(120.0));
    }

    #[test]
    fn missing_details_leave_only_a_lower_bound() {
        let plan = plan([
            yearly("2026-02-25"),
            BudgetItem { due_date: None, cost_type: Some(CostType::Variable), ..yearly("2026-02-25") },
            BudgetItem { debit: None, ..split("2026-02-25", 0) },
            BudgetItem { others_pay_days_after: None, ..split("2026-02-25", 0) },
        ]);
        let view = reserve_target(&plan, day("2027-02-10"));
        assert_eq!((view.target, view.at_least), (None, euros(120.0)));
        assert_eq!(view.difference, Some(euros(-20.0)));
        let missing: Vec<_> = view.missing.iter().map(|gap| (gap.id, gap.problem.as_str())).collect();
        assert_eq!(missing.iter().map(|(id, _)| *id).collect::<Vec<_>>(), [Some(2), Some(3), Some(4)]);
        assert!(missing[0].1.contains("due_date"));
        assert!(missing[1].1.contains("(debit)"));
        assert!(missing[2].1.contains("others_pay_days_after"));
    }

    #[test]
    fn missing_settings_are_named() {
        let view = reserve_target(&Plan::default(), day("2027-02-10"));
        assert_eq!((view.target, view.at_least, view.next_refill), (None, Money::ZERO, None));
        assert_eq!(view.missing.iter().map(|gap| gap.id).collect::<Vec<_>>(), [None, None, None]);

        let mut plan = plan([yearly("2026-02-25")]);
        plan.settings.reserve_account = Some("Typo".to_string());
        plan.settings.reserve_pots.push("Unknown".to_string());
        let view = reserve_target(&plan, day("2027-02-10"));
        assert_eq!((view.target, view.at_least, view.balance), (None, euros(120.0), None));
        assert!(view.missing[0].problem.contains("Typo"));
        assert!(view.missing[1].problem.contains("Unknown"));
    }

    #[test]
    fn the_balance_is_the_one_known_on_that_day() {
        let plan = plan([yearly("2026-02-25")]);
        let view = reserve_target(&plan, day("2027-02-10"));
        assert_eq!((view.balance, view.balance_date), (Some(euros(100.0)), Some(day("2027-01-31"))));
        assert_eq!(view.difference, Some(euros(-20.0)));
        let before = reserve_target(&plan, day("2027-01-30"));
        assert_eq!((before.balance, before.difference), (None, None));
        assert!(before.target.is_some());
    }

    #[test]
    fn upcoming_payments_are_what_leaves_my_account() {
        let mut plan = plan([
            BudgetItem { interval_months: 3, debit: Some(Debit::Share), ..split("2026-11-30", 0) },
            split("2026-02-01", 5),
            BudgetItem { interval_months: 1, ..yearly("2026-02-10") },
            BudgetItem { paid_by: Some("employer".to_string()), ..yearly("2026-02-10") },
            BudgetItem { valid_to: Some(day("2027-02-09")), ..yearly("2026-02-10") },
            BudgetItem { kind: ItemKind::Saving, pot: None, ..yearly("2026-05-30") },
        ]);
        plan.today = day("2027-02-01");
        let payments = upcoming_payments(&plan, day("2027-05-30"));
        let payments: Vec<_> = payments.iter().map(|payment| (payment.id, payment.date, payment.amount)).collect();
        assert_eq!(
            payments,
            [
                (2, day("2027-02-01"), euros(120.0)),
                (1, day("2027-02-28"), euros(60.0)),
                (1, day("2027-05-30"), euros(60.0)),
                (6, day("2027-05-30"), euros(120.0)),
            ]
        );
    }

    #[test]
    fn the_demo_plan_has_a_target() {
        let mut connection = crate::database::test_connection();
        let demo: serde_json::Value =
            serde_json::from_str(include_str!("../../../doc/examples/demo-plan.json")).unwrap();
        crate::planning::tools::run(&mut connection, "import_plan", serde_json::json!({ "plan": demo })).unwrap();
        let plan = crate::planning::store::load(&mut connection, day("2027-01-01")).unwrap();

        // New Year is no working day, so January's refill is still to come
        let view = reserve_target(&plan, plan.today);
        assert_eq!(view.next_refill, Some(day("2027-01-04")));
        let items: Vec<_> = view.items.iter().map(|item| (item.name.as_str(), item.target)).collect();
        assert_eq!(
            items,
            [
                ("Broadcasting fee", euros(36.72)),    // 55.08 - 2 * 9.18
                ("Liability insurance", euros(46.8)),  // 62.40 - 3 * 5.20
                ("Travel insurance", euros(21.0)),     // 36.00 - 5 * 3.00
                ("Cloud storage", euros(50.0)),        // 99.99 - 6 * 8.3325
                ("Household insurance", euros(47.78)), // 88.20 - 11 * 3.675
            ]
        );
        assert_eq!(view.target, Some(euros(202.29)));
        assert_eq!(view.difference, Some(euros(-50.43)));
    }

    // --- the same question answered by trying it out ---

    /// Numbers that look random and are the same in every run.
    struct Random(u64);

    impl Random {
        fn between(&mut self, low: i32, high: i32) -> i32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            low + (self.0 % (high - low + 1) as u64) as i32
        }

        fn percent(&mut self, chance: i32) -> bool {
            self.between(1, 100) <= chance
        }
    }

    /// One item in all its versions, a refill day and a day to ask for.
    fn random_case(random: &mut Random) -> (Vec<BudgetItem>, i32, Day) {
        let due = Month::default().add(12 * 26 + random.between(0, 11)).day(random.between(1, 31));
        let date = day("2027-01-01").add_days(random.between(0, 1500).into());
        let near_due = due.0.day() as i32 + random.between(-4, 4);
        let refill_day = if random.percent(50) { near_due.clamp(1, 31) } else { random.between(1, 31) };
        let mut item = BudgetItem {
            amount: Money(random.between(500, 200_000).into()),
            interval_months: random.between(1, 24),
            ..yearly(&due.to_string())
        };
        if random.percent(50) {
            item.split_by = random.between(2, 4).into();
            item.debit = Some(if random.percent(80) { Debit::Full } else { Debit::Share });
            let longest = if random.percent(80) { 60 } else { 366 };
            item.others_pay_days_after = Some(random.between(0, longest));
        }
        if random.percent(20) {
            item.valid_from = Some(date.add_days(random.between(-400, 0).into()));
        }

        let mut versions = vec![item];
        for _ in 0..random.between(0, 2) {
            let last = versions.last_mut().unwrap();
            let change = last.valid_from.unwrap_or(date.add_days(-400)).add_days(random.between(1, 900).into());
            last.valid_to = Some(change.add_days(-1));
            let pause = if random.percent(20) { random.between(1, 400) } else { 0 };
            let amount = Money::from_cents(last.amount.cents() * f64::from(random.between(50, 200)) / 100.0);
            let next =
                BudgetItem { amount, valid_from: Some(change.add_days(pause.into())), valid_to: None, ..last.clone() };
            versions.push(next);
        }
        if random.percent(20) {
            let last = versions.last_mut().unwrap();
            let start = last.valid_from.unwrap_or(date);
            last.valid_to = Some(start.add_days(random.between(0, 1500).into()));
        }
        (versions, refill_day, date)
    }

    /// Runs the account day by day and returns what is left in cents after the tightest bill of the next 28 years.
    fn left_at_the_tightest(versions: &[BudgetItem], refill_day: i32, date: Day, balance: Money) -> Option<f64> {
        let on = |day: Day| {
            versions.iter().find(|version| {
                version.valid_from.is_none_or(|from| from <= day) && version.valid_to.is_none_or(|to| day <= to)
            })
        };
        let is_due = |version: &BudgetItem, day: Day| {
            let due = version.due_date.unwrap();
            let months = (day.month().year() - due.month().year()) * 12 + day.month().number() - due.month().number();
            months % version.interval_months == 0 && day == day.month().day(due.0.day() as i32)
        };
        let end = versions.iter().filter_map(|version| version.valid_from).fold(date, Day::max).add_months(28 * 12);

        let mut balance = balance.cents();
        let mut tightest: Option<f64> = None;
        let mut refill_waits = false;
        let mut bills_waiting: Vec<&BudgetItem> = Vec::new();
        let mut repayments: Vec<(Day, bool, f64)> = Vec::new();
        let mut today = date.add_days(-400);
        while today <= end || !bills_waiting.is_empty() {
            refill_waits |= today == today.month().day(refill_day);
            bills_waiting.extend(on(today).filter(|version| today <= end && is_due(version, today)));
            // what is booked before the day asked for, and refills and repayments of that day, are in the balance
            let (open, counts) = (today >= date, today > date);
            if working_day(today) == today {
                if std::mem::take(&mut refill_waits) && counts {
                    let share =
                        |item: &BudgetItem| item.amount.cents() / f64::from(item.interval_months) / item.split_by;
                    balance += on(today).map_or(0.0, share);
                }
                for bill in bills_waiting.drain(..) {
                    let my_part = bill.amount.cents() / bill.split_by;
                    if bill.debit == Some(Debit::Full) {
                        let days = bill.others_pay_days_after.unwrap();
                        repayments.push((today.add_days(days.into()), open, bill.amount.cents() - my_part));
                    }
                    if open {
                        let all = bill.split_by == 1.0 || bill.debit == Some(Debit::Full);
                        balance -= if all { bill.amount.cents() } else { my_part };
                        tightest = Some(tightest.map_or(balance, |left| left.min(balance)));
                    }
                }
                repayments.retain(|(day, for_open_bill, cents)| {
                    let arrives = *day <= today;
                    if arrives && (counts || *for_open_bill) {
                        balance += cents;
                    }
                    !arrives
                });
            }
            today = today.add_days(1);
        }
        tightest
    }

    #[test]
    fn the_target_is_enough_and_a_cent_less_is_not() {
        let mut random = Random(20_270_101);
        let (mut too_low, mut too_high) = (Vec::new(), Vec::new());
        let mut needed = 0;
        for _ in 0..600 {
            let (versions, refill_day, date) = random_case(&mut random);
            let mut plan = plan(versions.clone());
            plan.settings.refill_day = Some(refill_day);
            let target = reserve_target(&plan, date).target.unwrap();
            // the target is rounded, so up to half a cent can be missing or left
            let left = left_at_the_tightest(&versions, refill_day, date, target).unwrap_or(f64::INFINITY);
            needed += i32::from(target > Money::ZERO);
            let case = format!("{date}, refill {refill_day}, target {target}, left {left} cents: {versions:?}");
            if left < -0.51 {
                too_low.push(case);
            } else if target > Money::ZERO && left - 1.0 >= -0.49 {
                too_high.push(case);
            }
        }
        assert!(needed > 300, "only {needed} cases need anything");
        let first = too_low.iter().chain(&too_high).next();
        assert!(first.is_none(), "{} too low, {} too high, e.g. {}", too_low.len(), too_high.len(), first.unwrap());
    }
}
