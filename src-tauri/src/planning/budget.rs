//! The monthly budget, the transfers to the pots, and the costs that are not paid monthly.

use chrono::Months;

use super::{
    matching::*,
    model::*,
    plan::*,
    types::*,
    views::*,
    wealth::portfolio_on,
};

// --- items -------------------------------------------------------------------------------------------------------------

/// Items that apply on at least one day of the month.
pub fn active(plan: &Plan, month: Month) -> impl Iterator<Item = &Row<BudgetItem>> {
    plan.items.iter().filter(move |item| {
        item.valid_from.is_none_or(|from| from <= month.last()) && item.valid_to.is_none_or(|to| to >= month.first())
    })
}

pub fn active_on(plan: &Plan, day: Day) -> impl Iterator<Item = &Row<BudgetItem>> {
    plan.items
        .iter()
        .filter(move |item| item.valid_from.is_none_or(|from| from <= day) && item.valid_to.is_none_or(|to| day <= to))
}

/// My share per month in cents, not rounded. Nothing if somebody else pays.
pub fn monthly_share(item: &BudgetItem) -> f64 {
    if item.paid_by.is_some() {
        return 0.0;
    }
    monthly_total(item) / item.split_by
}

/// Full amount per month in cents, before splitting, not rounded.
pub fn monthly_total(item: &BudgetItem) -> f64 {
    item.amount.cents() / f64::from(item.interval_months)
}

/// Due dates from a day on while the item applies, oldest first. All are counted from the date entered, so that a 31st
/// does not drift.
pub fn due_dates(item: &BudgetItem, from: Day) -> impl Iterator<Item = Day> {
    let from = item.valid_from.map_or(from, |start| start.max(from));
    let end = item.valid_to;
    let interval = i64::from(item.interval_months.max(1));
    item.due_date.into_iter().flat_map(move |entered| {
        let months = |day: Day| i64::from(day.month().year()) * 12 + i64::from(day.month().number());
        let first = (months(from) - months(entered)).div_euclid(interval);
        (first..)
            .map_while(move |n| shifted(entered, n * interval))
            .filter(move |due| *due >= from)
            .take_while(move |due| end.is_none_or(|end| *due <= end))
    })
}

/// The next one that is still to be paid, or an overdue one. Also if the amount changes before: then it is a bill of the version that follows.
fn next_due(plan: &Plan, item: &Row<BudgetItem>) -> Option<Day> {
    let item = completed(plan, item);
    let next = open_dates(plan, &item).next();
    next.or_else(|| {
        let start = item.valid_to?.add_days(1);
        let next = plan.items.iter().find(|next| next.valid_from == Some(start) && same_name(&next.name, &item.name))?;
        next_due(plan, next)
    })
}

/// `None` beyond the end of the calendar.
fn shifted(day: Day, months: i64) -> Option<Day> {
    let span = Months::new(months.unsigned_abs().try_into().ok()?);
    if months < 0 { day.0.checked_sub_months(span) } else { day.0.checked_add_months(span) }.map(Day)
}

// --- budget ------------------------------------------------------------------------------------------------------------

pub fn budget(plan: &Plan, month: Month) -> BudgetView {
    let (others, mine): (Vec<_>, Vec<_>) = active(plan, month).partition(|item| item.paid_by.is_some());
    let lines = |kind: ItemKind| mine.iter().filter(|item| item.kind == kind).map(|item| line(plan, item)).collect();
    let expenses = || mine.iter().filter(|item| item.kind == ItemKind::Expense);

    let mut sections = Vec::new();
    for cost_type in [CostType::Fixed, CostType::Security, CostType::Variable] {
        for essential in [true, false] {
            let items: Vec<_> =
                expenses().filter(|item| cost_type_of(item) == cost_type && item.essential == essential).collect();
            if !items.is_empty() {
                sections.push(BudgetSection {
                    title: format!("{} – {}", title(cost_type), if essential { "essential" } else { "extra" }),
                    cost_type,
                    essential,
                    total: Money::from_cents(items.iter().map(|item| monthly_share(item)).sum()),
                    lines: items.iter().map(|item| line(plan, item)).collect(),
                });
            }
        }
    }

    BudgetView {
        month,
        totals: totals(plan, month),
        income: lines(ItemKind::Income),
        expenses: sections,
        savings: lines(ItemKind::Saving),
        paid_by_others: others.iter().map(|item| line(plan, item)).collect(),
        by_area: slices(expenses().map(|item| (item.area.as_str(), monthly_share(item)))),
        by_cost_type: slices(expenses().map(|item| (title(cost_type_of(item)), monthly_share(item)))),
        upcoming_changes: upcoming_changes(plan, month),
    }
}

pub fn totals(plan: &Plan, month: Month) -> BudgetTotals {
    let sum = |wanted: fn(&BudgetItem) -> bool| -> f64 {
        active(plan, month).filter(|item| wanted(item)).map(|item| monthly_share(item)).sum()
    };
    let income = sum(|item| item.kind == ItemKind::Income);
    let expenses = sum(|item| item.kind == ItemKind::Expense);
    let saving = sum(|item| item.kind == ItemKind::Saving);
    BudgetTotals {
        income: Money::from_cents(income),
        expenses: Money::from_cents(expenses),
        saving: Money::from_cents(saving),
        left: Money::from_cents(income - expenses - saving),
        saving_rate: (income > 0.0).then(|| round_share(saving / income)),
        saving_rate_target: plan.settings.saving_rate_target,
        optional_expenses: Money::from_cents(sum(|item| item.kind == ItemKind::Expense && !item.essential)),
        yearly_reserve: Money::from_cents(sum(|item| item.kind == ItemKind::Expense && item.interval_months > 1)),
        emergency_need: Money::from_cents(sum(|item| item.kind != ItemKind::Income && item.covered_by_emergency_fund)),
    }
}

/// Every expense has a cost type (`BudgetItem::check`). Without one it must still not vanish from the sections.
fn cost_type_of(item: &BudgetItem) -> CostType {
    item.cost_type.unwrap_or(CostType::Variable)
}

fn title(cost_type: CostType) -> &'static str {
    match cost_type {
        CostType::Fixed => "Fixed costs",
        CostType::Security => "Security",
        CostType::Variable => "Variable costs",
    }
}

fn line(plan: &Plan, item: &Row<BudgetItem>) -> BudgetLine {
    BudgetLine {
        id: item.id,
        item: item.data.clone(),
        monthly_share: Money::from_cents(monthly_share(item)),
        monthly_total: Money::from_cents(monthly_total(item)),
        yearly_share: Money::from_cents(monthly_share(item) * 12.0),
        next_due: next_due(plan, item),
        booked: booked(plan, item),
    }
}

fn upcoming_changes(plan: &Plan, month: Month) -> Vec<BudgetChange> {
    let mut changes: Vec<_> = plan
        .items
        .iter()
        .flat_map(|item| {
            [(item.valid_to, false), (item.valid_from, true)].into_iter().filter_map(move |(date, starts)| {
                Some(BudgetChange {
                    id: item.id,
                    name: item.name.clone(),
                    date: date.filter(|date| *date > month.last())?,
                    starts,
                    monthly_share: Money::from_cents(monthly_share(item)),
                })
            })
        })
        .collect();
    changes.sort_by_key(|change| (change.date, change.starts));
    changes
}

/// Entries with the same name together, in the order in which the names first appear.
fn grouped<'a, T>(entries: impl Iterator<Item = (&'a str, T)>) -> Vec<(&'a str, Vec<T>)> {
    let mut groups: Vec<(&str, Vec<T>)> = Vec::new();
    for (name, entry) in entries {
        match groups.iter_mut().find(|(known, _)| same_name(known, name)) {
            Some((_, entries)) => entries.push(entry),
            None => groups.push((name, vec![entry])),
        }
    }
    groups
}

/// Sums per label with their share of the whole, largest first. Labels without an amount are left out.
fn slices<'a>(parts: impl Iterator<Item = (&'a str, f64)>) -> Vec<Slice> {
    let mut sums: Vec<(&str, f64)> = grouped(parts.filter(|(_, cents)| *cents > 0.0))
        .into_iter()
        .map(|(label, cents)| (label, cents.iter().sum()))
        .collect();
    sums.sort_by(|a, b| b.1.total_cmp(&a.1));
    let total: f64 = sums.iter().map(|(_, cents)| cents).sum();
    sums.into_iter()
        .map(|(label, cents)| Slice {
            label: label.to_string(),
            amount: Money::from_cents(cents),
            share: Some(round_share(cents / total)),
        })
        .collect()
}

// --- transfers ---------------------------------------------------------------------------------------------------------

pub fn transfers(plan: &Plan, month: Month) -> TransfersView {
    let portfolio = portfolio_on(plan, plan.today);
    let (income, costs): (Vec<_>, Vec<_>) =
        active(plan, month).filter(|item| monthly_share(item) > 0.0).partition(|item| item.kind == ItemKind::Income);
    let (with_pot, without_pot): (Vec<_>, Vec<_>) = costs.into_iter().partition(|item| item.pot.is_some());
    // income that arrives in the pot itself does not have to be transferred
    let arrives_in = |pot: &str| -> f64 {
        let there = income.iter().filter(|item| item.pot.as_deref().is_some_and(|name| same_name(name, pot)));
        there.map(|item| monthly_share(item)).sum()
    };

    let pots = grouped(with_pot.iter().map(|item| (item.pot.as_deref().unwrap_or_default(), *item)));
    let pots = pots.iter().map(|(name, items)| {
        let pot = plan.pot(name);
        let group = pot.and_then(|pot| pot.group.as_deref()).unwrap_or(name);
        let pot = pot.map_or_else(|| Pot { name: name.to_string(), ..Default::default() }, |pot| pot.data.clone());
        let directly = arrives_in(name);
        (group, ((sum(items) - directly).max(0.0), pot_transfer(plan, Some(pot), items, directly, portfolio)))
    });
    let mut groups: Vec<(f64, TransferGroup)> = grouped(pots)
        .into_iter()
        .map(|(name, mut pots)| {
            pots.sort_by(|a, b| b.0.total_cmp(&a.0));
            let total = pots.iter().map(|(monthly, _)| monthly).sum();
            let pots = pots.into_iter().map(|(_, pot)| pot).collect();
            (total, TransferGroup { name: name.to_string(), total: Money::from_cents(total), pots })
        })
        .collect();
    groups.sort_by(|a, b| b.0.total_cmp(&a.0));

    let total = Money::from_cents(groups.iter().map(|(total, _)| total).sum());
    let stays_on_main_account = Money::from_cents(sum(&without_pot));
    let mut groups: Vec<_> = groups.into_iter().map(|(_, group)| group).collect();
    if !without_pot.is_empty() {
        groups.push(TransferGroup {
            name: "Main account".to_string(),
            total: stays_on_main_account,
            pots: vec![pot_transfer(plan, None, &without_pot, 0.0, portfolio)],
        });
    }
    TransfersView {
        month,
        total,
        stays_on_main_account,
        withdrawal_rate: plan.settings.withdrawal_rate,
        portfolio,
        groups,
    }
}

fn sum(items: &[&Row<BudgetItem>]) -> f64 {
    items.iter().map(|item| monthly_share(item)).sum()
}

fn pot_transfer(
    plan: &Plan,
    pot: Option<Pot>,
    items: &[&Row<BudgetItem>],
    arrives_directly: f64,
    portfolio: Money,
) -> PotTransfer {
    let costs = sum(items);
    let monthly = (costs - arrives_directly).max(0.0);
    let capital_needed = costs * 12.0 / plan.settings.withdrawal_rate;
    let covered = round_share((portfolio.cents() / capital_needed).clamp(0.0, 1.0));
    let transfer = PotTransfer {
        monthly: Money::from_cents(monthly),
        arrives_directly: (arrives_directly > 0.0).then(|| Money::from_cents(arrives_directly)),
        capital_needed: Money::from_cents(capital_needed),
        covered_by_portfolio: Some(covered),
        items: slices(items.iter().map(|item| (item.name.as_str(), monthly_share(item)))),
        ..Default::default()
    };
    let Some(pot) = pot else {
        return transfer;
    };

    let mut notes: Vec<String> = pot.note.iter().cloned().collect();
    let same_account = |other: &&Row<Pot>| match (&other.account, &pot.account) {
        (Some(other), Some(account)) => same_name(other, account),
        _ => false,
    };
    let neighbours: Vec<&str> = plan
        .pots
        .iter()
        .filter(same_account)
        .map(|other| other.name.as_str())
        .filter(|name| !same_name(name, &pot.name))
        .collect();
    let balance = if neighbours.is_empty() {
        let account = pot.account.as_deref().and_then(|account| plan.account_named(account));
        account.and_then(|account| account.balance_on(plan.today))
    } else {
        notes.push(format!("Balance unknown: the account also holds {}", neighbours.join(", ")));
        None
    };
    let balance_date = balance.map(|balance| balance.date);
    let balance = balance.map(|balance| balance.amount);
    let missing = pot.cap.zip(balance).map(|(cap, balance)| cap - balance);
    if missing.is_some_and(|missing| missing <= Money::ZERO) {
        notes.push("Full: the cap is reached, the transfer can pause".to_string());
    }
    PotTransfer {
        pot: Some(pot.name),
        account: pot.account,
        balance,
        balance_date,
        cap: pot.cap,
        filled: pot.cap.zip(balance).and_then(|(cap, balance)| balance.share_of(cap)),
        // without the tolerance, 300 / (100 / 3) would take a tenth month
        months_until_full: missing
            .map(|missing| (missing.cents() / (monthly + arrives_directly) - 1e-9).ceil().max(0.0) as i32),
        note: (!notes.is_empty()).then(|| notes.join(". ")),
        ..transfer
    }
}

// --- yearly costs ------------------------------------------------------------------------------------------------------

pub fn yearly_costs(plan: &Plan, month: Month) -> YearlyCostsView {
    let completed: Vec<_> = active(plan, month)
        .filter(|item| item.kind != ItemKind::Income && item.interval_months > 1 && item.paid_by.is_none())
        .map(|item| completed(plan, item))
        .collect();
    let items: Vec<_> = completed.iter().collect();
    let (budgets, bills): (Vec<_>, Vec<_>) =
        items.iter().copied().partition(|item| item.cost_type == Some(CostType::Variable));
    let costs = |items: &[&Row<BudgetItem>]| items.iter().map(|item| yearly_cost(plan, item, month)).collect();
    let year = month.year();
    let calendar = (1..=12).filter_map(|number| {
        let due: Vec<_> = items
            .iter()
            .filter(|item| due_months(item, year).contains(&number))
            .map(|item| (item.name.as_str(), item.amount.cents() / item.split_by))
            .collect();
        let total = Money::from_cents(due.iter().map(|(_, share)| share).sum());
        (!due.is_empty()).then(|| CalendarMonth { month: number, total, bills: slices(due.into_iter()) })
    });
    YearlyCostsView {
        month,
        yearly_total: Money::from_cents(sum(&items) * 12.0),
        monthly_reserve: Money::from_cents(sum(&items)),
        monthly_reserve_bills: Money::from_cents(sum(&bills)),
        by_area: slices(items.iter().map(|item| (item.area.as_str(), monthly_share(item)))),
        calendar: calendar.collect(),
        due_date_unknown: bills.iter().filter(|item| item.due_date.is_none()).map(|item| item.name.clone()).collect(),
        bills: costs(&bills),
        budgets: costs(&budgets),
    }
}

fn yearly_cost(plan: &Plan, item: &Row<BudgetItem>, month: Month) -> YearlyCost {
    YearlyCost {
        id: item.id,
        name: item.name.clone(),
        area: item.area.clone(),
        amount: item.amount,
        interval_months: item.interval_months,
        split_by: item.split_by,
        my_yearly_share: Money::from_cents(monthly_share(item) * 12.0),
        monthly_reserve: Money::from_cents(monthly_share(item)),
        due_months: due_months(item, month.year()),
        next_due: next_due(plan, item),
        due_from_transactions: is_due_by_bookings(plan, item.id),
        pot: item.pot.clone(),
    }
}

/// Calendar months of a year in which an item is due, 1 = January. An item that is not due in that year counts with the
/// month it is due in next.
fn due_months(item: &BudgetItem, year: i32) -> Vec<i32> {
    let Some(due) = item.due_date.map(Day::month) else {
        return Vec::new();
    };
    let interval = item.interval_months.max(1);
    let first = ((due.year() - year) * 12 + due.number() - 1).rem_euclid(interval);
    (first..12.max(first + 1)).step_by(interval as usize).map(|month| month % 12 + 1).collect()
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn day(text: &str) -> Day {
        text.parse().unwrap()
    }

    fn month(text: &str) -> Month {
        text.parse().unwrap()
    }

    fn expense(name: &str, euros: f64) -> BudgetItem {
        BudgetItem {
            name: name.to_string(),
            cost_type: Some(CostType::Fixed),
            amount: Money::from_euros(euros),
            ..Default::default()
        }
    }

    fn of_kind(kind: ItemKind, name: &str, euros: f64) -> BudgetItem {
        BudgetItem { kind, cost_type: None, ..expense(name, euros) }
    }

    fn rows<T>(data: impl IntoIterator<Item = T>) -> Vec<Row<T>> {
        (1..).zip(data).map(Row::from).collect()
    }

    fn plan(items: impl IntoIterator<Item = BudgetItem>) -> Plan {
        Plan { today: day("2027-01-15"), items: rows(items), ..Default::default() }
    }

    fn account(name: &str, kind: AccountKind, euros: f64) -> Account {
        let balance =
            Balance { date: day("2026-12-31"), amount: Money::from_euros(euros), source: "manual".to_string() };
        Account { name: name.to_string(), kind, balances: vec![balance], ..Default::default() }
    }

    fn euros(euros: f64) -> Money {
        Money::from_euros(euros)
    }

    fn next_due(item: &BudgetItem, from: Day) -> Option<Day> {
        due_dates(item, from).next()
    }

    fn names(lines: &[BudgetLine]) -> Vec<&str> {
        lines.iter().map(|line| line.item.name.as_str()).collect()
    }

    fn labels(slices: &[Slice]) -> Vec<(&str, Money)> {
        slices.iter().map(|slice| (slice.label.as_str(), slice.amount)).collect()
    }

    #[test]
    fn an_empty_plan_gives_empty_results() {
        let plan = Plan::default();
        let month = Month::default();
        assert_eq!(totals(&plan, month), BudgetTotals::default());
        assert!(budget(&plan, month).expenses.is_empty());
        assert!(transfers(&plan, month).groups.is_empty());
        assert!(yearly_costs(&plan, month).calendar.is_empty());
    }

    #[test]
    fn totals_count_my_share_only() {
        let plan = plan([
            of_kind(ItemKind::Income, "Salary", 3000.0),
            BudgetItem { split_by: 2.0, covered_by_emergency_fund: true, ..expense("Rent", 1000.0) },
            BudgetItem { interval_months: 12, essential: false, ..expense("Club", 100.0) },
            BudgetItem { paid_by: Some("employer".to_string()), ..expense("Phone", 40.0) },
            of_kind(ItemKind::Saving, "Fund", 600.0),
        ]);
        let totals = totals(&plan, month("2027-01"));
        assert_eq!(totals.income, euros(3000.0));
        assert_eq!(totals.expenses, euros(508.33)); // 500 + 8.333
        assert_eq!(totals.saving, euros(600.0));
        assert_eq!(totals.left, euros(1891.67));
        assert_eq!(totals.saving_rate, Some(0.2));
        assert_eq!(totals.optional_expenses, euros(8.33));
        assert_eq!(totals.yearly_reserve, euros(8.33));
        assert_eq!(totals.emergency_need, euros(500.0));
    }

    #[test]
    fn shares_are_rounded_once_at_the_end() {
        let item = || BudgetItem { interval_months: 3, ..expense("Third", 1.0) };
        let plan = plan([item(), item(), item()]);
        let view = budget(&plan, month("2027-01"));
        assert_eq!(view.expenses[0].lines[0].monthly_share, euros(0.33));
        assert_eq!(view.totals.expenses, euros(1.0));
    }

    #[test]
    fn without_income_there_is_no_saving_rate() {
        let totals = totals(&plan([of_kind(ItemKind::Saving, "Fund", 50.0)]), month("2027-01"));
        assert_eq!(totals.saving_rate, None);
        assert_eq!(totals.left, euros(-50.0));
    }

    #[test]
    fn items_apply_from_their_first_to_their_last_day() {
        let plan = plan([
            BudgetItem { valid_to: Some(day("2027-02-28")), ..expense("Old", 10.0) },
            BudgetItem { valid_from: Some(day("2027-03-01")), ..expense("New", 12.0) },
            BudgetItem { valid_from: Some(day("2027-03-31")), ..expense("Late", 5.0) },
        ]);
        let expenses = |text| totals(&plan, month(text)).expenses;
        assert_eq!(expenses("2027-02"), euros(10.0));
        assert_eq!(expenses("2027-03"), euros(17.0));
    }

    #[test]
    fn the_end_of_one_version_and_the_start_of_the_next_are_announced() {
        let plan = plan([
            BudgetItem { valid_from: Some(day("2027-07-01")), ..expense("Gym", 35.0) },
            BudgetItem { valid_to: Some(day("2027-06-30")), ..expense("Gym", 30.0) },
            BudgetItem { valid_to: Some(day("2027-05-31")), ..expense("Cinema", 20.0) },
        ]);
        let changes = budget(&plan, month("2027-05")).upcoming_changes;
        let changes: Vec<_> = changes.iter().map(|change| (change.id, change.starts, change.monthly_share)).collect();
        assert_eq!(changes, [(2, false, euros(30.0)), (1, true, euros(35.0))]);
    }

    #[test]
    fn a_bill_after_a_price_change_is_still_the_next_one() {
        let bill = BudgetItem { interval_months: 12, due_date: Some(day("2026-06-11")), ..expense("Cloud", 99.0) };
        let plan = plan([
            BudgetItem { valid_to: Some(day("2027-01-31")), ..bill.clone() },
            BudgetItem { valid_from: Some(day("2027-02-01")), amount: euros(120.0), ..bill.clone() },
            BudgetItem { valid_to: Some(day("2027-01-31")), name: "Ends".to_string(), ..bill },
        ]);
        let view = budget(&plan, month("2027-01"));
        let dates: Vec<_> = view.expenses[0].lines.iter().map(|line| line.next_due).collect();
        assert_eq!(dates, [Some(day("2027-06-11")), None]);
    }

    #[test]
    fn due_dates_are_counted_from_the_date_entered() {
        let item =
            |due, interval_months| BudgetItem { due_date: Some(day(due)), interval_months, ..expense("Bill", 1.0) };
        let monthly: Vec<_> = due_dates(&item("2026-01-31", 1), day("2027-02-01")).take(3).collect();
        assert_eq!(monthly, [day("2027-02-28"), day("2027-03-31"), day("2027-04-30")]);
        // a due date in the future repeats backwards, too
        assert_eq!(next_due(&item("2031-11-20", 12), day("2027-01-15")), Some(day("2027-11-20")));
        assert_eq!(next_due(&item("2026-10-15", 3), day("2027-01-15")), Some(day("2027-01-15")));
        assert_eq!(next_due(&item("2026-10-14", 3), day("2027-01-15")), Some(day("2027-04-14")));
        // an absurd interval runs into the end of the calendar, not into a panic
        assert_eq!(next_due(&item("2026-10-14", i32::MAX), day("2027-01-15")), None);
    }

    #[test]
    fn an_item_is_due_only_while_it_applies() {
        let item = BudgetItem { due_date: Some(day("2026-03-10")), interval_months: 12, ..expense("Bill", 1.0) };
        let ended = BudgetItem { valid_to: Some(day("2027-03-09")), ..item.clone() };
        assert_eq!(next_due(&ended, day("2027-01-15")), None);
        let later = BudgetItem { valid_from: Some(day("2027-06-01")), ..item };
        assert_eq!(next_due(&later, day("2027-01-15")), Some(day("2028-03-10")));
        assert_eq!(next_due(&expense("No date", 1.0), day("2027-01-15")), None);
    }

    #[test]
    fn sections_are_ordered_and_what_others_pay_is_kept_apart() {
        let typed =
            |cost_type, essential, name| BudgetItem { cost_type: Some(cost_type), essential, ..expense(name, 10.0) };
        let plan = plan([
            typed(CostType::Variable, true, "Food"),
            typed(CostType::Security, true, "Liability"),
            typed(CostType::Fixed, false, "Gym"),
            typed(CostType::Fixed, true, "Rent"),
            BudgetItem { paid_by: Some("employer".to_string()), ..expense("Phone", 20.0) },
            of_kind(ItemKind::Income, "Salary", 100.0),
        ]);
        let view = budget(&plan, month("2027-01"));
        let titles: Vec<_> = view.expenses.iter().map(|section| section.title.as_str()).collect();
        assert_eq!(
            titles,
            ["Fixed costs – essential", "Fixed costs – extra", "Security – essential", "Variable costs – essential"]
        );
        assert_eq!(names(&view.expenses[1].lines), ["Gym"]);
        assert_eq!(names(&view.income), ["Salary"]);
        assert_eq!(names(&view.paid_by_others), ["Phone"]);
        assert_eq!(view.paid_by_others[0].monthly_share, Money::ZERO);
        assert_eq!(view.paid_by_others[0].monthly_total, euros(20.0));
        assert_eq!(labels(&view.by_cost_type)[0], ("Fixed costs", euros(20.0)));
        assert_eq!(view.by_cost_type[0].share, Some(0.5));
    }

    #[test]
    fn areas_are_added_up_largest_first() {
        let item = |area: &str, euros| BudgetItem { area: area.to_string(), ..expense("Item", euros) };
        let view = budget(&plan([item("pets", 20.0), item("housing", 50.0), item("Pets", 40.0)]), month("2027-01"));
        assert_eq!(labels(&view.by_area), [("pets", euros(60.0)), ("housing", euros(50.0))]);
    }

    #[test]
    fn transfers_are_grouped_and_the_main_account_comes_last() {
        let item = |pot: &str, name, euros| BudgetItem { pot: Some(pot.to_string()), ..expense(name, euros) };
        let pot = |name: &str, group: Option<&str>| Pot {
            name: name.to_string(),
            group: group.map(str::to_string),
            ..Default::default()
        };
        let mut plan = plan([
            expense("Rent", 900.0),
            item("Car", "Repairs", 30.0),
            item("cat ", "Food", 45.0),
            item("Cat", "Vet", 15.0),
            item("Not entered", "Presents", 70.0),
            BudgetItem { paid_by: Some("employer".to_string()), ..item("Car", "Fuel", 50.0) },
            of_kind(ItemKind::Income, "Salary", 2000.0),
        ]);
        plan.pots = rows([pot("Car", Some("Reserves")), pot("Cat", Some("Reserves")), pot("Unused", None)]);
        plan.accounts = rows([
            account("Depot", AccountKind::Depot, 9000.0),
            account("Coins", AccountKind::Crypto, 1000.0),
            account("Savings", AccountKind::Savings, 5000.0),
            Account { shared: true, ..account("Joint depot", AccountKind::Depot, 7000.0) },
        ]);

        let view = transfers(&plan, month("2027-01"));
        assert_eq!(view.total, euros(160.0));
        assert_eq!(view.stays_on_main_account, euros(900.0));
        assert_eq!(view.portfolio, euros(10_000.0));
        let groups: Vec<_> = view.groups.iter().map(|group| (group.name.as_str(), group.total)).collect();
        assert_eq!(groups, [("Reserves", euros(90.0)), ("Not entered", euros(70.0)), ("Main account", euros(900.0))]);
        let cat = &view.groups[0].pots[0];
        assert_eq!((cat.pot.as_deref(), cat.monthly), (Some("Cat"), euros(60.0)));
        assert_eq!(labels(&cat.items), [("Food", euros(45.0)), ("Vet", euros(15.0))]);
        assert_eq!(cat.capital_needed, euros(18_000.0)); // 60 * 12 / 4 %
        assert_eq!(cat.covered_by_portfolio, Some(0.555556));
        assert_eq!(view.groups[0].pots[1].covered_by_portfolio, Some(1.0));
        assert_eq!(view.groups[2].pots[0].pot, None);
    }

    /// A card for fuel that the employer tops up.
    #[rstest]
    #[case::part_of_the_costs(30.0, 20.0, 120.0)]
    #[case::all_of_them(50.0, 0.0, 100.0)]
    #[case::more_than_needed(80.0, 0.0, 100.0)]
    fn income_can_arrive_in_a_pot(#[case] voucher: f64, #[case] transfer: f64, #[case] total: f64) {
        let in_pot = |item: BudgetItem, pot: &str| BudgetItem { pot: Some(pot.to_string()), ..item };
        let plan = plan([
            of_kind(ItemKind::Income, "Salary", 2000.0),
            in_pot(of_kind(ItemKind::Income, "Voucher", voucher), "fuel card "),
            in_pot(of_kind(ItemKind::Income, "Nothing to pay", 10.0), "Other card"),
            in_pot(expense("Fuel", 50.0), "Fuel card"),
            in_pot(expense("Presents", 100.0), "Fun"),
        ]);
        let view = transfers(&plan, month("2027-01"));
        assert_eq!(view.total, euros(total));
        let pots: Vec<_> = view.groups.iter().flat_map(|group| &group.pots).collect();
        assert_eq!(pots.iter().map(|pot| pot.pot.as_deref().unwrap()).collect::<Vec<_>>(), ["Fun", "Fuel card"]);
        assert_eq!((pots[1].monthly, pots[1].arrives_directly), (euros(transfer), Some(euros(voucher))));
        // without the job, the costs are still there
        assert_eq!(pots[1].capital_needed, euros(15_000.0)); // 50 * 12 / 4 %
        assert_eq!((pots[0].monthly, pots[0].arrives_directly), (euros(100.0), None));
        // it stays an income
        assert_eq!(totals(&plan, month("2027-01")).income, euros(2010.0 + voucher));
    }

    #[test]
    fn what_arrives_directly_fills_a_pot_too() {
        let in_pot = |item: BudgetItem| BudgetItem { pot: Some("Cat".to_string()), ..item };
        let mut plan = plan([in_pot(of_kind(ItemKind::Income, "Gift", 150.0)), in_pot(expense("Vet", 100.0))]);
        let account_name = Some("Cat savings".to_string());
        plan.pots = rows([Pot { name: "Cat".to_string(), account: account_name, cap: Some(euros(700.0)), ..Default::default() }]);
        plan.accounts = rows([account("Cat savings", AccountKind::Savings, 400.0)]);
        let cat = transfers(&plan, month("2027-01")).groups.remove(0).pots.remove(0);
        assert_eq!((cat.monthly, cat.months_until_full), (euros(0.0), Some(2)));
    }

    #[test]
    fn a_pot_knows_how_long_it_takes_to_fill() {
        let filled = |cap, balance, monthly| {
            let mut plan = plan([BudgetItem { pot: Some("Cat".to_string()), ..expense("Vet", monthly) }]);
            let cap = Some(euros(cap));
            let account_name = Some("Cat savings".to_string());
            plan.pots = rows([Pot { name: "Cat".to_string(), account: account_name, cap, ..Default::default() }]);
            plan.accounts = rows([account("Cat savings", AccountKind::Savings, balance)]);
            transfers(&plan, month("2027-01")).groups.remove(0).pots.remove(0)
        };
        let pot = filled(800.0, 400.0, 100.0);
        assert_eq!((pot.filled, pot.months_until_full, pot.note), (Some(0.5), Some(4), None));
        assert_eq!(pot.balance_date, Some(day("2026-12-31")));
        assert_eq!(filled(800.0, 399.0, 100.0).months_until_full, Some(5));
        let full = filled(800.0, 850.0, 100.0);
        assert_eq!((full.monthly, full.months_until_full), (euros(100.0), Some(0)));
        assert!(full.note.unwrap().contains("cap is reached"));
    }

    #[test]
    fn pots_on_one_account_have_no_balance_of_their_own() {
        let mut plan = plan([BudgetItem { pot: Some("Cat".to_string()), ..expense("Vet", 10.0) }]);
        let pot = |name: &str| Pot {
            name: name.to_string(),
            account: Some("Savings".to_string()),
            cap: Some(euros(100.0)),
            ..Default::default()
        };
        plan.pots = rows([pot("Cat"), pot("Car")]);
        plan.accounts = rows([account("Savings", AccountKind::Savings, 500.0)]);
        let cat = transfers(&plan, month("2027-01")).groups.remove(0).pots.remove(0);
        assert_eq!((cat.balance, cat.filled, cat.months_until_full), (None, None, None));
        assert!(cat.note.unwrap().contains("Car"));
    }

    #[test]
    fn yearly_costs_separate_bills_from_budgets() {
        let plan = plan([
            BudgetItem { interval_months: 3, split_by: 2.0, due_date: Some(day("2026-11-30")), ..expense("Fee", 60.0) },
            BudgetItem { interval_months: 12, due_date: Some(day("2026-05-01")), ..expense("Insurance", 120.0) },
            BudgetItem { interval_months: 12, ..expense("Domain", 24.0) },
            BudgetItem { interval_months: 12, cost_type: Some(CostType::Variable), ..expense("Fuel", 600.0) },
            expense("Rent", 900.0),
            BudgetItem { interval_months: 12, paid_by: Some("employer".to_string()), ..expense("Car", 300.0) },
            BudgetItem { interval_months: 12, ..of_kind(ItemKind::Income, "Bonus", 1000.0) },
        ]);
        let view = yearly_costs(&plan, month("2027-01"));
        let list = |costs: &[YearlyCost]| costs.iter().map(|cost| cost.name.clone()).collect::<Vec<_>>();
        assert_eq!(list(&view.bills), ["Fee", "Insurance", "Domain"]);
        assert_eq!(list(&view.budgets), ["Fuel"]);
        assert_eq!(view.bills[0].due_months, [2, 5, 8, 11]);
        assert_eq!(view.bills[0].next_due, Some(day("2027-02-28")));
        assert_eq!(view.bills[0].my_yearly_share, euros(120.0));
        assert_eq!(view.yearly_total, euros(864.0));
        assert_eq!(view.monthly_reserve, euros(72.0));
        assert_eq!(view.monthly_reserve_bills, euros(22.0));
        assert_eq!(view.due_date_unknown, ["Domain"]);
        let calendar: Vec<_> = view.calendar.iter().map(|month| (month.month, month.total)).collect();
        assert_eq!(calendar, [(2, euros(30.0)), (5, euros(150.0)), (8, euros(30.0)), (11, euros(30.0))]);
        assert_eq!(labels(&view.calendar[1].bills), [("Insurance", euros(120.0)), ("Fee", euros(30.0))]);
    }

    #[test]
    fn the_calendar_shows_every_bill_of_the_year() {
        let item =
            |due, interval_months| BudgetItem { due_date: Some(day(due)), interval_months, ..expense("Bill", 50.0) };
        let months = |item: BudgetItem, shown| {
            let view = yearly_costs(&plan([item]), month(shown));
            let calendar: Vec<_> = view.calendar.iter().map(|month| month.month).collect();
            assert_eq!(calendar, view.bills[0].due_months);
            calendar
        };
        assert_eq!(months(item("2027-01-10", 5), "2027-03"), [1, 6, 11]);
        assert_eq!(months(item("2027-01-10", 5), "2028-03"), [4, 9]);
        assert_eq!(months(item("2027-11-10", 7), "2027-03"), [4, 11]);
        assert_eq!(months(item("2027-01-10", 18), "2028-03"), [7]);
        // not due at all in 2028: shown with the month it is due in next
        assert_eq!(months(item("2027-05-10", 24), "2028-03"), [5]);
    }

    #[test]
    fn the_demo_plan_adds_up() {
        let mut connection = crate::database::test_connection();
        let demo: serde_json::Value =
            serde_json::from_str(include_str!("../../../doc/examples/demo-plan.json")).unwrap();
        crate::planning::tools::run(&mut connection, "import_plan", serde_json::json!({ "plan": demo })).unwrap();
        let plan = crate::planning::store::load(&mut connection, day("2027-01-01")).unwrap();

        let view = budget(&plan, month("2027-01"));
        assert_eq!(view.totals.income, euros(3280.0));
        assert_eq!(view.totals.expenses, euros(1598.47));
        assert_eq!(view.totals.saving, euros(700.0));
        let transfers = transfers(&plan, month("2027-01"));
        // together 2298.47, apart from rounding
        assert_eq!((transfers.total, transfers.stays_on_main_account), (euros(1454.89), euros(843.59)));
        let cat = transfers.groups.iter().flat_map(|group| &group.pots).find(|pot| pot.pot.as_deref() == Some("Cat"));
        // (800 - 412.50) / (48 + 240 / 12)
        assert_eq!(cat.unwrap().months_until_full, Some(6));
        assert_eq!(yearly_costs(&plan, month("2027-01")).due_date_unknown, Vec::<String>::new());
    }
}
