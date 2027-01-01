//! What is left until the next salary: the balance, and what the recurring payments still take and bring before it.

use super::{
    bookings::known_days,
    inputs::*,
    matching::*,
    model::*,
    plan::*,
    recurring::*,
    types::*,
    views::*,
};

/// Days after which a balance or the transactions are too old for the answer.
const TOO_OLD_DAYS: i64 = 7;
/// An income below this part of the largest one does not make a payday
const SMALL_INCOME: f64 = 0.1;

pub fn until_payday(plan: &Plan, input: UntilPaydayInput) -> Result<UntilPaydayView, String> {
    let asked = input.account.as_ref().map(|account| plan.account_called(account)).transpose()?;
    let salary = payday_income(plan, asked);
    let account = asked.or_else(|| plan.account(salary?.account_id));
    let mut missing = Vec::new();
    let Some(account) = account else {
        missing.push("No monthly income is found in the transactions. Import them, or name the account.".to_string());
        return Ok(nothing_known(plan, missing));
    };

    let today = plan.today;
    let balance = account.balance_on(today);
    // the salary can be in the balance, but not in the transactions yet
    let is_paid = |salary: &Stream, day: Day| {
        plan.account(salary.account_id).is_some_and(|account| Unseen::of(plan, account).contains(day))
    };
    // an overdue salary can come any day
    let payday = salary.and_then(|salary| match salary.next? {
        day if is_paid(salary, day) => salary.expected().find(|next| *next > day && *next >= today),
        day => Some(day.max(today)),
    });
    match salary {
        None => missing.push("No monthly income is found in the transactions, so the payday is not known.".to_string()),
        Some(salary) => {
            let late = salary.missing_since.or(salary.next.filter(|day| *day < today));
            missing.extend(late.map(|day| match is_paid(salary, day) {
                true => format!("{} was expected on {day}. It should be in the balance already.", salary.payee),
                false => format!("{} was expected on {day} and is not booked yet.", salary.payee),
            }));
        }
    }
    missing.extend(what_is_old(plan, account, balance));

    let mut expected = Vec::new();
    if let Some(payday) = payday {
        expected = expected_before(plan, account, payday, salary, &mut missing);
        missing.extend(only_planned(plan, account, payday));
    }
    let sum = |incoming: bool| {
        let payments = expected.iter().filter(|payment| (payment.amount > Money::ZERO) == incoming);
        payments.map(|payment| payment.amount).sum::<Money>()
    };
    let (still_in, still_out) = (sum(true), -sum(false));
    let days = payday.map(|payday| days_between(today, payday).max(1));
    let available = payday.and(balance).map(|balance| balance.amount + still_in - still_out);
    Ok(UntilPaydayView {
        today,
        account: Some(account.name.clone()),
        balance: balance.map(|balance| balance.amount),
        balance_date: balance.map(|balance| balance.date),
        payday,
        income: salary.map(|salary| salary.payee.clone()),
        expected,
        still_out,
        still_in,
        available,
        days: days.map(|days| days as i32),
        per_day: available.zip(days).map(|(available, days)| Money::from_cents(available.cents() / days as f64)),
        missing,
    })
}

fn days_between(from: Day, to: Day) -> i64 {
    (to.0 - from.0).num_days()
}

/// Days after the last transaction of an account, up to its balance. What was booked then is in the balance, but nobody
/// can see it.
struct Unseen(Option<(Day, Day)>);

impl Unseen {
    fn of(plan: &Plan, account: &Row<Account>) -> Self {
        let balance = account.balance_on(plan.today).map(|balance| balance.date);
        Unseen(last_booking(plan, account).zip(balance))
    }

    fn contains(&self, day: Day) -> bool {
        self.0.is_some_and(|(last, balance)| last < day && day <= balance)
    }
}

fn last_booking(plan: &Plan, account: &Row<Account>) -> Option<Day> {
    known_days(plan, Some(account.id)).first().map(|known| known.last.min(plan.today))
}

/// The income that decides the payday. What an account itself gets counts only if it is not just some interest.
fn payday_income<'a>(plan: &'a Plan, asked: Option<&Row<Account>>) -> Option<&'a Stream> {
    let largest = salary(plan, None);
    let own = asked.and_then(|account| salary(plan, Some(account.id)));
    let is_small = |own: &&Stream| {
        largest.is_some_and(|largest| own.usual_amount.cents() < largest.usual_amount.cents() * SMALL_INCOME)
    };
    own.filter(|own| !is_small(own)).or(largest).or(own)
}

/// The largest monthly income that is not a transfer and still comes.
fn salary(plan: &Plan, account_id: Option<i32>) -> Option<&Stream> {
    let mine = |stream: &&Stream| match account_id {
        Some(id) => stream.account_id == id,
        None => plan.account(stream.account_id).is_some_and(|account| !account.shared),
    };
    let income = |stream: &&Stream| stream.incoming && !stream.own_transfer && stream.interval_months == 1;
    let comes = plan.found().streams.iter().filter(|stream| !stream.has_ended() && stream.currency == "EUR");
    comes.filter(income).filter(mine).max_by_key(|stream| stream.usual_amount)
}

fn nothing_known(plan: &Plan, missing: Vec<String>) -> UntilPaydayView {
    UntilPaydayView {
        today: plan.today,
        account: None,
        balance: None,
        balance_date: None,
        payday: None,
        income: None,
        expected: Vec::new(),
        still_out: Money::ZERO,
        still_in: Money::ZERO,
        available: None,
        days: None,
        per_day: None,
        missing,
    }
}

/// An old balance or a gap after the last import makes the answer uncertain.
fn what_is_old(plan: &Plan, account: &Row<Account>, balance: Option<&Balance>) -> Vec<String> {
    let mut old = Vec::new();
    let last_booking = last_booking(plan, account);
    match (balance, last_booking) {
        (None, _) => old.push(format!("The balance of {} is not known.", account.name)),
        (Some(balance), Some(last)) if balance.date < last => old.push(format!(
            "The balance is of {}, but there are transactions until {last}. What was booked in between is missing in it.",
            balance.date
        )),
        (Some(balance), _) if days_between(balance.date, plan.today) > TOO_OLD_DAYS => {
            let days = days_between(balance.date, plan.today);
            old.push(format!("The balance is of {}, so it is {days} days old.", balance.date));
        }
        _ => {}
    }
    match last_booking {
        None => old.push(format!("There are no transactions of {}.", account.name)),
        Some(last) if days_between(last, plan.today) > TOO_OLD_DAYS => {
            old.push(format!("The transactions of {} end on {last}. What came after is not known.", account.name));
        }
        _ => {}
    }
    old
}

/// Every payment of the account that is still to come before payday, in order of the days. The salary itself is none of
/// them, also if it is late.
fn expected_before(
    plan: &Plan,
    account: &Row<Account>,
    payday: Day,
    salary: Option<&Stream>,
    missing: &mut Vec<String>,
) -> Vec<ExpectedPayment> {
    let account_name = |id: Option<i32>| id.and_then(|id| plan.account(id)).map(|account| account.name.clone());
    let mut expected = Vec::new();
    for (index, stream) in plan.found().streams.iter().enumerate() {
        let is_salary = salary.is_some_and(|salary| std::ptr::eq(salary, stream));
        if stream.account_id != account.id || stream.has_ended() || is_salary {
            continue;
        }
        let item = plan.found().item_of_stream(index).and_then(|(id, _)| plan.item(id));
        // what should have come long ago is not on its way any more
        let recent = plan.today.add_days(-stream.grace_days());
        let days = stream.expected().take_while(|day| *day < payday);
        for date in days.filter(|day| *day >= recent || Some(*day) == stream.missing_since) {
            if stream.currency != "EUR" {
                missing.push(format!(
                    "{} {} to {} on {date} is not counted, because it is not in euros.",
                    stream.usual_amount, stream.currency, stream.payee
                ));
                continue;
            }
            let last = (stream.last, stream.last_amount);
            let amount = item.filter(|_| !stream.varies);
            let amount = amount.map_or(stream.usual_amount, |item| {
                next_amount(plan, item.id, last, stream.usual_amount, date)
            });
            expected.push(ExpectedPayment {
                date,
                amount: if stream.incoming { amount } else { -amount },
                payee: stream.payee.clone(),
                budget_item: item.map(|item| item.name.clone()),
                other_account: account_name(stream.other_account),
                varies: stream.varies,
                late: date < plan.today,
            });
        }
    }
    for bill in single_bills(plan, payday).into_iter().filter(|bill| bill.booking.account_id == account.id) {
        expected.push(ExpectedPayment {
            date: bill.date,
            amount: if bill.booking.amount > Money::ZERO { bill.amount } else { -bill.amount },
            payee: shown_name(bill.booking),
            budget_item: Some(bill.item.name.clone()),
            other_account: account_name(bill.booking.other_account),
            varies: false,
            late: bill.date < plan.today,
        });
    }
    expected.sort_by_key(|payment| payment.date);

    let unseen = Unseen::of(plan, account);
    let (in_balance, expected): (Vec<_>, Vec<_>) =
        expected.into_iter().partition(|payment| unseen.contains(payment.date));
    if let (false, Some((last, balance))) = (in_balance.is_empty(), unseen.0) {
        let named = in_balance.iter().map(|payment| format!("{} ({} on {})", payment.payee, payment.amount, payment.date));
        missing.push(format!(
            "Due after the last transaction of {last}, but before the balance of {balance}, so it should be in the balance \
             already and is not counted: {}.",
            named.collect::<Vec<_>>().join(", ")
        ));
    }
    expected
}

/// Bills in the plan that the transactions do not show. Nobody knows whether they leave this account, so they are named,
/// not counted.
fn only_planned(plan: &Plan, account: &Row<Account>, payday: Day) -> Vec<String> {
    let elsewhere = |item: &Row<BudgetItem>| {
        if let Some(booked) = booked(plan, item) {
            return !same_name(&booked.account, &account.name);
        }
        let Some(pot) = item.pot.as_deref() else { return false };
        let in_reserve = plan.settings.reserve_pots.iter().any(|name| same_name(name, pot));
        let of_pot = plan.pot(pot).and_then(|pot| pot.account.as_deref());
        let paid_from = of_pot.or(plan.settings.reserve_account.as_deref().filter(|_| in_reserve));
        paid_from.is_some_and(|name| !same_name(name, &account.name))
    };
    let costs = |item: &&Row<BudgetItem>| item.kind != ItemKind::Income && item.amount != Money::ZERO;
    let items = plan.items.iter().filter(|item| costs(item) && item.paid_by.is_none());
    let unseen: Vec<_> = items.filter(|item| !is_expected(plan, item) && !elsewhere(item)).collect();
    let due = unseen.iter().filter_map(|item| {
        let due = super::budget::due_dates(item, plan.today).next().filter(|due| *due < payday)?;
        let amount = Money::from_cents(super::reserve::outflow(item));
        Some(format!("{} ({amount} on {due})", item.name))
    });
    let due: Vec<String> = due.collect();
    // what depends on behaviour has no due date, and a saving is no bill
    let is_bill = |item: &BudgetItem| item.kind == ItemKind::Expense && item.cost_type != Some(CostType::Variable);
    let without_date: Vec<&str> = super::budget::active_on(plan, plan.today)
        .filter(|item| item.due_date.is_none() && is_bill(item) && unseen.iter().any(|one| one.id == item.id))
        .map(|item| item.name.as_str())
        .collect();
    let mut missing = Vec::new();
    if !due.is_empty() {
        missing.push(format!("In the plan, but not in the transactions, so not counted: {}.", due.join(", ")));
    }
    if !without_date.is_empty() {
        missing.push(format!("Not counted, because nobody knows when it is due: {}.", without_date.join(", ")));
    }
    missing
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::{
        super::bookings::Booking,
        *,
    };

    fn day(text: &str) -> Day {
        text.parse().unwrap()
    }

    fn euros(euros: f64) -> Money {
        Money::from_euros(euros)
    }

    /// Payee with euros on a day of each month from July to December.
    type Short<'a> = (i32, &'a str, f64, i32);

    /// On 15 December 2026, with transactions until the day before and 1,000 € on Main (1).
    fn plan(payments: &[Short]) -> Plan {
        let account = |id, name: &str, euros| {
            let balance =
                Balance { date: day("2026-12-14"), amount: Money::from_euros(euros), source: "manual".to_string() };
            Row { id, data: Account { name: name.to_string(), balances: vec![balance], ..Default::default() } }
        };
        let mut plan = Plan {
            today: day("2026-12-15"),
            accounts: vec![account(1, "Main", 1000.0), account(2, "Pot account", 300.0)],
            ..Default::default()
        };
        for month in (0..6).map(|n| day("2026-07-01").month().add(n)) {
            for (account_id, payee, amount, on) in payments {
                let booking = Booking {
                    account_id: *account_id,
                    day: month.day(*on),
                    amount: euros(*amount),
                    currency: "EUR".to_string(),
                    counterparty: Some(payee.to_string()),
                    ..Default::default()
                };
                plan.bookings.extend(Some(booking).filter(|booking| booking.day < plan.today));
            }
        }
        for account_id in [1, 2] {
            plan.bookings.push(Booking { account_id, day: day("2026-12-14"), ..Default::default() });
        }
        plan.bookings.sort_by_key(|booking| booking.day);
        (1..).zip(&mut plan.bookings).for_each(|(id, booking)| booking.id = id);
        plan.found = Default::default();
        plan
    }

    fn ask(plan: &Plan, account: Option<&str>) -> UntilPaydayView {
        until_payday(plan, UntilPaydayInput { account: account.map(|name| NameOrId(name.to_string())) }).unwrap()
    }

    const USUAL: [Short; 5] = [
        (1, "Employer", 3000.0, 28),
        (1, "Landlord", -800.0, 3),
        (1, "Music", -12.0, 20),
        (1, "Child benefit", 250.0, 16),
        (2, "Insurer", -40.0, 21),
    ];

    #[test]
    fn says_what_is_left_until_the_next_salary() {
        let view = ask(&plan(&USUAL), None);
        assert_eq!((view.account.as_deref(), view.income.as_deref()), (Some("Main"), Some("Employer")));
        assert_eq!((view.payday, view.days), (Some(day("2026-12-28")), Some(13)));
        // the 20th is a Sunday; the rent comes after payday, and the insurer is paid from the other account
        let expected: Vec<_> = view.expected.iter().map(|one| (one.date, one.payee.as_str(), one.amount)).collect();
        assert_eq!(
            expected,
            [(day("2026-12-16"), "Child benefit", euros(250.0)), (day("2026-12-21"), "Music", euros(-12.0))]
        );
        assert_eq!((view.still_in, view.still_out), (euros(250.0), euros(12.0)));
        assert_eq!((view.available, view.per_day), (Some(euros(1238.0)), Some(euros(95.23))));
        assert_eq!(view.missing, Vec::<String>::new());
    }

    #[test]
    fn another_account_has_the_same_payday() {
        let view = ask(&plan(&USUAL), Some("pot account"));
        assert_eq!((view.payday, view.available), (Some(day("2026-12-28")), Some(euros(260.0))));
    }

    #[test]
    fn a_payment_that_is_some_days_late_still_counts() {
        let mut plan = plan(&USUAL);
        plan.bookings.retain(|booking| booking.day < day("2026-12-01") || booking.amount == Money::ZERO);
        plan.today = day("2026-12-07");
        plan.bookings.iter_mut().filter(|one| one.amount == Money::ZERO).for_each(|one| one.day = day("2026-12-06"));
        plan.found = Default::default();
        let rent = &ask(&plan, None).expected[0];
        assert_eq!((rent.payee.as_str(), rent.date, rent.late), ("Landlord", day("2026-12-03"), true));
    }

    #[test]
    fn says_what_is_missing() {
        // no income
        let view = ask(&plan(&USUAL[1..3]), None);
        assert_eq!((view.account, view.payday, view.available), (None, None, None));
        assert!(view.missing[0].contains("No monthly income"), "{:?}", view.missing);
        let view = ask(&plan(&USUAL[1..3]), Some("Main"));
        assert_eq!((view.balance, view.payday, view.available), (Some(euros(1000.0)), None, None));
        assert!(view.missing[0].contains("No monthly income"), "{:?}", view.missing);

        // no balance
        let mut without = plan(&USUAL);
        without.accounts[0].data.balances.clear();
        let view = ask(&without, None);
        assert_eq!((view.available, view.per_day, view.still_out), (None, None, euros(12.0)));
        assert!(view.missing[0].contains("balance of Main is not known"), "{:?}", view.missing);

        // a balance from before the last transactions
        let mut old = plan(&USUAL);
        old.accounts[0].data.balances[0].date = day("2026-12-01");
        assert!(ask(&old, None).missing[0].contains("until 2026-12-14"));

        // nothing imported for weeks
        let mut old = plan(&USUAL);
        old.today = day("2026-12-27");
        old.found = Default::default();
        let missing = ask(&old, None).missing;
        assert!(missing[0].contains("13 days old") && missing[1].contains("end on 2026-12-14"), "{missing:?}");
    }

    #[test]
    fn names_bills_that_are_only_in_the_plan() {
        let mut plan = plan(&USUAL);
        let bill = BudgetItem {
            name: "Membership".to_string(),
            amount: euros(60.0),
            interval_months: 12,
            due_date: Some(day("2025-12-18")),
            ..Default::default()
        };
        plan.items = vec![Row { id: 1, data: bill }];
        plan.found = Default::default();
        assert!(ask(&plan, None).missing[0].contains("Membership (60.00 on 2026-12-18)"));
    }

    /// Without what the payee booked from a day on, and with transactions until another day.
    fn change(plan: &mut Plan, payee: &str, from: &str, until: &str) {
        plan.bookings.retain(|one| one.counterparty.as_deref() != Some(payee) || one.day < day(from));
        plan.bookings.retain(|one| one.day <= day(until) || one.amount == Money::ZERO);
        plan.bookings.iter_mut().filter(|one| one.amount == Money::ZERO).for_each(|one| one.day = day(until));
        plan.bookings.sort_by_key(|booking| booking.day);
        plan.found = Default::default();
    }

    /// 1,000 € is what there is, whether the salary is late or already in the balance.
    #[rstest]
    #[case::some_days_late(10, "2026-12-14", "2026-12-15", "not booked yet")]
    #[case::long_overdue(3, "2026-12-14", "2026-12-31", "not booked yet")]
    #[case::in_the_balance(10, "2026-12-09", "2027-01-08", "in the balance already")]
    fn an_overdue_salary_is_not_counted(
        #[case] on: i32,
        #[case] until: &str,
        #[case] payday: &str,
        #[case] missing: &str,
    ) {
        let mut plan = plan(&[(1, "Employer", 3000.0, on)]);
        change(&mut plan, "Employer", "2026-12-01", until);
        let view = ask(&plan, None);
        assert_eq!((view.payday, view.still_in, view.available), (Some(day(payday)), euros(0.0), Some(euros(1000.0))));
        assert!(view.missing[0].contains(missing), "{:?}", view.missing);
    }

    #[test]
    fn what_should_be_in_the_balance_is_not_subtracted_again() {
        let mut plan = plan(&[(1, "Employer", 3000.0, 28), (1, "Landlord", -800.0, 10)]);
        change(&mut plan, "Landlord", "2026-12-01", "2026-12-09");
        let view = ask(&plan, None);
        assert_eq!((view.available, view.expected.len()), (Some(euros(1000.0)), 0));
        assert!(view.missing[0].contains("Landlord (-800.00 on 2026-12-10)"), "{:?}", view.missing);
        // the balance is as old as the transactions
        plan.accounts[0].data.balances[0].date = day("2026-12-09");
        assert_eq!(ask(&plan, None).available, Some(euros(200.0)));
    }

    /// A bill of 480 € a year, booked in these years.
    fn with_yearly_bill(days: &[&str]) -> Plan {
        let mut plan = plan(&USUAL[..1]);
        plan.bookings.extend(days.iter().map(|date| Booking {
            id: 100,
            account_id: 1,
            day: day(date),
            amount: euros(-480.0),
            currency: "EUR".to_string(),
            counterparty: Some("Seaguard".to_string()),
            text: "Car insurance".to_string(),
            ..Default::default()
        }));
        plan.bookings.sort_by_key(|booking| booking.day);
        (1..).zip(&mut plan.bookings).for_each(|(id, booking)| booking.id = id);
        let bill = BudgetItem {
            name: "Car insurance".to_string(),
            amount: euros(480.0),
            interval_months: 12,
            ..Default::default()
        };
        plan.items = vec![Row { id: 1, data: bill }];
        plan.found = Default::default();
        plan
    }

    #[rstest]
    #[case::booked_once(&["2025-12-21"], Some(("2026-12-21", false)))]
    #[case::booked_twice(&["2024-12-20", "2025-12-22"], Some(("2026-12-21", false)))]
    #[case::overdue(&["2025-12-04"], Some(("2026-12-04", true)))]
    #[case::overdue_twice(&["2024-12-04", "2025-12-04"], Some(("2026-12-04", true)))]
    #[case::after_payday(&["2026-01-10"], None)]
    fn a_yearly_bill_counts(#[case] days: &[&str], #[case] expected: Option<(&str, bool)>) {
        let view = ask(&with_yearly_bill(days), None);
        let found = view.expected.first().map(|one| (one.date, one.amount, one.late));
        assert_eq!(found, expected.map(|(date, late)| (day(date), euros(-480.0), late)));
        assert_eq!((view.expected.len(), view.missing), (usize::from(expected.is_some()), vec![]));
    }

    /// The bookings know the old price, and the plan the new one from a day on.
    #[test]
    fn a_new_price_in_the_plan_counts() {
        let mut plan = plan(&[(1, "Employer", 3000.0, 28), (1, "Rent", -800.0, 20)]);
        let rent = |amount| BudgetItem { name: "Rent".to_string(), amount: euros(amount), ..Default::default() };
        let before = BudgetItem { valid_to: Some(day("2026-11-30")), ..rent(800.0) };
        let now = BudgetItem { valid_from: Some(day("2026-12-01")), ..rent(900.0) };
        plan.items = vec![Row { id: 1, data: before }, Row { id: 2, data: now }];
        plan.found = Default::default();
        assert_eq!(ask(&plan, None).still_out, euros(900.0));
        // without a change, the bank knows better
        plan.items[1].data.valid_from = Some(day("2026-06-01"));
        plan.items[0].data.valid_to = Some(day("2026-05-31"));
        plan.found = Default::default();
        assert_eq!(ask(&plan, None).still_out, euros(800.0));
    }

    #[test]
    fn some_interest_makes_no_payday() {
        let view = ask(&plan(&[(1, "Employer", 3000.0, 28), (2, "Bank", 1.37, 18)]), Some("Pot account"));
        assert_eq!((view.payday, view.income.as_deref()), (Some(day("2026-12-28")), Some("Employer")));
        assert_eq!(view.available, Some(euros(301.37)));
    }

    #[test]
    fn names_bills_without_a_date() {
        let mut plan = plan(&USUAL);
        let item = |name: &str, cost_type| BudgetItem {
            name: name.to_string(),
            amount: euros(77.0),
            cost_type: Some(cost_type),
            ..Default::default()
        };
        let paused = BudgetItem { amount: Money::ZERO, ..item("Course", CostType::Fixed) };
        let items = [item("Gym", CostType::Fixed), item("Food", CostType::Variable), paused];
        plan.items = (1..).zip(items).map(|(id, data)| Row { id, data }).collect();
        plan.found = Default::default();
        assert_eq!(ask(&plan, None).missing, ["Not counted, because nobody knows when it is due: Gym."]);
    }
}
