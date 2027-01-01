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

pub fn until_payday(plan: &Plan, input: UntilPaydayInput) -> Result<UntilPaydayView, String> {
    let asked = input.account.as_ref().map(|account| plan.account_called(account)).transpose()?;
    let salary = asked.and_then(|account| salary(plan, Some(account.id))).or_else(|| salary(plan, None));
    let account = asked.or_else(|| plan.account(salary?.account_id));
    let mut missing = Vec::new();
    let Some(account) = account else {
        missing.push("No monthly income is found in the transactions. Import them, or name the account.".to_string());
        return Ok(nothing_known(plan, missing));
    };

    let today = plan.today;
    // an overdue salary can come any day
    let payday = salary.and_then(|salary| salary.next).map(|day| day.max(today));
    match salary {
        None => missing.push("No monthly income is found in the transactions, so the payday is not known.".to_string()),
        Some(salary) => {
            let late = salary.missing_since.or(salary.next.filter(|day| *day < today));
            missing.extend(late.map(|day| format!("{} was expected on {day} and is not booked yet.", salary.payee)));
        }
    }
    let balance = account.balance_on(today);
    missing.extend(what_is_old(plan, account, balance));

    let expected = payday.map(|payday| expected(plan, account.id, payday, &mut missing)).unwrap_or_default();
    if let Some(payday) = payday {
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
    let last_booking = known_days(plan, Some(account.id)).first().map(|known| known.last.min(plan.today));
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

/// Every payment of the account that is still to come before payday, in order of the days.
fn expected(plan: &Plan, account_id: i32, payday: Day, missing: &mut Vec<String>) -> Vec<ExpectedPayment> {
    let mut expected = Vec::new();
    let streams = plan.found().streams.iter().enumerate();
    for (index, stream) in streams.filter(|(_, stream)| stream.account_id == account_id && !stream.has_ended()) {
        let days = stream.expected().take_while(|day| *day < payday);
        // what should have come long ago is not on its way any more
        let recent = plan.today.add_days(-GRACE_DAYS);
        for date in days.filter(|day| *day >= recent || Some(*day) == stream.missing_since) {
            if stream.currency != "EUR" {
                missing.push(format!(
                    "{} {} to {} on {date} is not counted, because it is not in euros.",
                    stream.usual_amount, stream.currency, stream.payee
                ));
                continue;
            }
            let item = plan.found().item_of_stream(index).and_then(|(id, _)| plan.item(id));
            expected.push(ExpectedPayment {
                date,
                amount: if stream.incoming { stream.usual_amount } else { -stream.usual_amount },
                payee: stream.payee.clone(),
                budget_item: item.map(|item| item.name.clone()),
                other_account: stream.other_account.and_then(|id| plan.account(id)).map(|other| other.name.clone()),
                varies: stream.varies,
                late: date < plan.today,
            });
        }
    }
    expected.sort_by_key(|payment| payment.date);
    expected
}

/// Bills in the plan that are due before payday, but were never seen in the transactions. Nobody knows whether they leave
/// this account, so they are named, not counted.
fn only_planned(plan: &Plan, account: &Row<Account>, payday: Day) -> Option<String> {
    let elsewhere = |item: &BudgetItem| {
        let Some(pot) = item.pot.as_deref() else { return false };
        let in_reserve = plan.settings.reserve_pots.iter().any(|name| same_name(name, pot));
        let of_pot = plan.pot(pot).and_then(|pot| pot.account.as_deref());
        let paid_from = of_pot.or(plan.settings.reserve_account.as_deref().filter(|_| in_reserve));
        paid_from.is_some_and(|name| !same_name(name, &account.name))
    };
    let items = plan.items.iter().filter(|item| item.kind != ItemKind::Income && item.paid_by.is_none());
    let unseen = items.filter(|item| booked(plan, item).is_none() && !elsewhere(item));
    let due: Vec<String> = unseen
        .filter_map(|item| {
            let due = super::budget::due_dates(item, plan.today).next().filter(|due| *due < payday)?;
            Some(format!("{} ({} on {due})", item.name, item.amount))
        })
        .collect();
    (!due.is_empty()).then(|| format!("In the plan, but not in the transactions, so not counted: {}.", due.join(", ")))
}

#[cfg(test)]
mod tests {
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
}
