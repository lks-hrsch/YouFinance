//! Everything important at a glance.

use super::{
    budget,
    goals,
    matching,
    plan::*,
    reserve,
    taxes,
    types::*,
    views::*,
    wealth,
};

const UPCOMING_DAYS: i64 = 60;
const HISTORY_MONTHS: usize = 24;
/// Payments named in one hint
const NAMED: usize = 3;
/// A plan with rounded amounts is no mistake
const ROUNDED: f64 = 0.02;
/// From October on there is little time left to use the saver's allowance.
const ALLOWANCE_REMINDER_MONTH: i32 = 10;

/// `month` only decides which budget is shown; wealth is always as of today.
pub fn overview(plan: &Plan, month: Month) -> OverviewView {
    let today = plan.today;
    let budget = budget::budget(plan, month);
    let mut wealth = if month == today.month() {
        wealth::wealth_with(plan, today, &budget.totals)
    } else {
        wealth::wealth(plan, today)
    };
    let reserve = reserve::reserve_target(plan, today);
    let taxes = taxes::taxes(plan, None);
    let next_goal = plan
        .goals
        .iter()
        .filter(|goal| goal.kind == GoalKind::Step)
        .map(|goal| goals::goal_view(goal, &wealth))
        .find(|goal| !goal.reached);

    let earlier = wealth.history.len().saturating_sub(HISTORY_MONTHS);
    wealth.history.drain(..earlier);

    OverviewView {
        month,
        has_plan: !(plan.items.is_empty() && plan.accounts.is_empty() && plan.positions.is_empty()),
        hints: hints(plan, &budget, &wealth, &reserve, &taxes),
        totals: budget.totals,
        by_area: budget.by_area,
        net_worth: wealth.net_worth,
        portfolio: wealth.portfolio,
        liquid: wealth.liquid,
        debts: wealth.debts,
        assets: wealth.assets,
        other: wealth.other,
        history: wealth.history,
        emergency_fund: wealth.emergency_fund,
        reserve,
        upcoming_payments: reserve::upcoming_payments(plan, today.add_days(UPCOMING_DAYS)),
        next_goal,
        taxes,
        shared_accounts: wealth.accounts.into_iter().filter(|account| account.shared).collect(),
        evaluations: plan.evaluations.clone(),
    }
}

/// Warnings first.
fn hints(plan: &Plan, budget: &BudgetView, wealth: &WealthView, reserve: &ReserveView, taxes: &TaxesView) -> Vec<Hint> {
    let mut hints = budget_hints(budget);
    hints.extend(emergency_fund_hint(&wealth.emergency_fund));
    hints.extend(wealth.ratios.iter().filter_map(ratio_hint));
    if plan.settings.reserve_account.is_some() || !plan.settings.reserve_pots.is_empty() {
        hints.extend(reserve_hint(reserve));
    }
    hints.extend(booking_hints(plan));
    hints.extend(balance_hints(wealth));
    hints.extend(tax_hints(plan.today, taxes));
    hints.sort_by_key(|hint| !hint.warning);
    hints
}

fn warning(page: &str, text: String) -> Hint {
    Hint { warning: true, text, page: page.to_string() }
}

fn note(page: &str, text: String) -> Hint {
    Hint { warning: false, text, page: page.to_string() }
}

fn budget_hints(budget: &BudgetView) -> Vec<Hint> {
    let (month, totals) = (budget.month, &budget.totals);
    let mut hints = Vec::new();
    if totals.left < Money::ZERO {
        let over = euros(-totals.left);
        let text = format!("The plan for {month} does not work out: {over} more is planned than comes in.");
        hints.push(warning("budget", text));
    }
    let rates = totals.saving_rate.zip(totals.saving_rate_target);
    if let Some((rate, target)) = rates.filter(|(rate, target)| rate < target) {
        let missing = euros(Money::from_cents(totals.income.cents() * target) - totals.saving);
        let (rate, target) = (percent(rate), percent(target));
        let text = format!("You save {rate} of your income, the target is {target}: {missing} a month is missing.");
        hints.push(warning("budget", text));
    }
    hints
}

fn emergency_fund_hint(fund: &EmergencyFundView) -> Option<Hint> {
    let (months, target) = fund.months.zip(fund.target_months).filter(|(months, target)| months < target)?;
    let missing = euros(fund.target_amount? - fund.amount);
    let text = format!("The emergency fund covers {months} months, the target is {target}: {missing} is missing.");
    Some(warning("wealth", text))
}

fn ratio_hint(ratio: &Ratio) -> Option<Hint> {
    let (share, limit) = ratio.share.zip(ratio.limit).filter(|_| ratio.ok == Some(false))?;
    let (amount, share, limit) = (euros(ratio.amount), percent(share), percent(limit));
    Some(warning("wealth", format!("{}: {share} ({amount}) is above the limit of {limit}.", ratio.label)))
}

fn reserve_hint(reserve: &ReserveView) -> Option<Hint> {
    let account = reserve.account.as_deref().unwrap_or("The account for bills");
    if let Some(difference) = reserve.difference.filter(|difference| *difference < Money::ZERO) {
        let short = euros(-difference);
        let text = match reserve.target {
            Some(target) => format!("{account} should hold {} for upcoming bills: {short} is missing.", euros(target)),
            None => {
                let at_least = euros(reserve.at_least);
                format!("{account} should hold at least {at_least} for upcoming bills: at least {short} is missing.")
            }
        };
        return Some(warning("budget", text));
    }
    if reserve.target.is_some() {
        return None;
    }
    let missing = match reserve.missing.len() {
        1 => "1 detail is".to_string(),
        count => format!("{count} details are"),
    };
    let text = format!("{account}: what it should hold for upcoming bills is not known, because {missing} missing.");
    Some(note("budget", text))
}

/// Where the transactions do not fit the plan, in one hint per kind: what did not come, what costs something else, and
/// what is not planned at all.
fn booking_hints(plan: &Plan) -> Vec<Hint> {
    let found: Vec<_> =
        budget::active_on(plan, plan.today).filter_map(|item| Some((item, matching::booked(plan, item)?))).collect();
    let mut hints = Vec::new();

    let late = found.iter().filter_map(|(item, booked)| {
        let text = format!("{} ({}, {})", item.name, euros(booked.amount), booked.missing_since?);
        Some((booked.amount, text))
    });
    if let Some(late) = largest(late.collect()) {
        hints.push(warning("budget", format!("Expected, but not booked: {late}.")));
    }

    let changed = found.iter().filter_map(|(item, booked)| {
        let planned = booked
            .planned_amount
            .filter(|planned| (booked.amount - *planned).cents().abs() > planned.cents() * ROUNDED)?;
        let since = booked.changed_on.map(|day| format!(" since {day}")).unwrap_or_default();
        let text = format!("{} {} instead of {}{since}", item.name, euros(booked.amount), euros(planned));
        Some((Money((booked.amount - planned).0.abs()), text))
    });
    if let Some(changed) = largest(changed.collect()) {
        hints.push(warning("budget", format!("The bank books other amounts than planned: {changed}.")));
    }

    let not_in_plan: Vec<_> = matching::not_in_plan(plan).collect();
    if !plan.items.is_empty() && !not_in_plan.is_empty() {
        let total = Money::from_cents(not_in_plan.iter().map(|stream| stream.monthly()).sum());
        let named = not_in_plan.iter().map(|stream| (Money::from_cents(stream.monthly()), stream.payee.clone()));
        let named = largest(named.collect()).unwrap_or_default();
        let payments = if not_in_plan.len() == 1 { "payment is" } else { "payments are" };
        let text =
            format!("{} recurring {payments} not in the plan, {} a month: {named}.", not_in_plan.len(), euros(total));
        hints.push(note("transactions", text));
    }
    hints
}

/// The entries with the largest amounts, and how many more there are.
fn largest(mut entries: Vec<(Money, String)>) -> Option<String> {
    entries.sort_by_key(|(amount, _)| std::cmp::Reverse(*amount));
    let more = entries.len().saturating_sub(NAMED);
    let named: Vec<_> = entries.into_iter().take(NAMED).map(|(_, text)| text).collect();
    let more = if more > 0 { format!(" and {more} more") } else { String::new() };
    (!named.is_empty()).then(|| format!("{}{more}", named.join(", ")))
}

fn balance_hints(wealth: &WealthView) -> Vec<Hint> {
    let mut hints = Vec::new();
    if !wealth.without_balance.is_empty() {
        hints.push(warning("wealth", format!("No balance yet: {}.", wealth.without_balance.join(", "))));
    }
    if !wealth.outdated.is_empty() {
        let outdated: Vec<_> =
            wealth.outdated.iter().map(|balance| format!("{} ({})", balance.name, balance.balance_date)).collect();
        hints.push(warning("wealth", format!("Balances older than 35 days: {}.", outdated.join(", "))));
    }
    hints
}

fn tax_hints(today: Day, taxes: &TaxesView) -> Vec<Hint> {
    let year = taxes.year;
    if taxes.lines.is_empty() || year != today.month().year() {
        return Vec::new();
    }
    let mut hints = Vec::new();
    let limit = euros(taxes.limit);
    if taxes.granted > taxes.limit {
        let granted = euros(taxes.granted);
        let text = format!("Saver's allowance {year}: {granted} is granted to banks, but only {limit} is allowed.");
        hints.push(warning("wealth", text));
    }
    if taxes.used > taxes.limit {
        let over = euros(taxes.used - taxes.limit);
        let text = format!("Saver's allowance {year}: capital income is {over} above {limit} and is taxed.");
        hints.push(note("wealth", text));
    } else if taxes.left > Money::ZERO && today.month().number() >= ALLOWANCE_REMINDER_MONTH {
        let left = euros(taxes.left);
        let text = format!("Saver's allowance {year}: {left} is unused and expires at the end of the year.");
        hints.push(note("wealth", text));
    }
    hints
}

/// 1,234.56 €
fn euros(amount: Money) -> String {
    let text = amount.to_string();
    let (whole, cents) = text.split_once('.').unwrap_or((&text, "00"));
    let (sign, digits) = whole.strip_prefix('-').map_or(("", whole), |digits| ("-", digits));
    let groups: Vec<&str> =
        digits.as_bytes().rchunks(3).rev().filter_map(|group| std::str::from_utf8(group).ok()).collect();
    format!("{sign}{}.{cents} €", groups.join(","))
}

/// 12.5 %, without the decimal if it is zero
fn percent(share: f64) -> String {
    format!("{} %", (share * 1000.0).round() / 10.0)
}

#[cfg(test)]
mod tests {
    use serde_json::{
        json,
        Value,
    };

    use super::{
        super::{
            bookings::Booking,
            model::*,
        },
        *,
    };
    use crate::{
        database::test_connection,
        planning::{
            store,
            tools,
        },
    };

    fn day(text: &str) -> Day {
        text.parse().unwrap()
    }

    fn amount(euros: f64) -> Money {
        Money::from_euros(euros)
    }

    fn rows<T>(entries: Vec<T>) -> Vec<Row<T>> {
        (1..).zip(entries).map(Row::from).collect()
    }

    fn item(kind: ItemKind, euros: f64) -> BudgetItem {
        BudgetItem { name: "Item".to_string(), kind, amount: amount(euros), ..Default::default() }
    }

    fn account(name: &str, euros: f64) -> Account {
        let balance = Balance { date: day("2026-09-30"), amount: amount(euros), source: "manual".to_string() };
        Account { name: name.to_string(), emergency_fund: true, balances: vec![balance], ..Default::default() }
    }

    /// Meets all of its targets: 1000 in, 600 out, 300 saved, 6000 in the emergency fund
    fn plan() -> Plan {
        Plan {
            today: day("2026-09-30"),
            items: rows(vec![
                item(ItemKind::Income, 1000.0),
                BudgetItem { covered_by_emergency_fund: true, ..item(ItemKind::Expense, 600.0) },
                item(ItemKind::Saving, 300.0),
            ]),
            accounts: rows(vec![account("Savings", 6000.0)]),
            settings: Settings {
                saving_rate_target: Some(0.3),
                emergency_fund_target_months: Some(10.0),
                consumer_goods_max_share: Some(0.3),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    fn hints_of(plan: &Plan) -> Vec<(bool, String)> {
        let view = overview(plan, plan.today.month());
        view.hints.into_iter().map(|hint| (hint.warning, hint.text)).collect()
    }

    fn warn(text: &str) -> (bool, String) {
        (true, text.to_string())
    }

    fn info(text: &str) -> (bool, String) {
        (false, text.to_string())
    }

    #[test]
    fn an_empty_plan_says_so_and_nothing_else() {
        let view = overview(&Plan::default(), Month::default());
        assert!(!view.has_plan);
        assert_eq!((view.hints, view.next_goal, view.net_worth), (Vec::new(), None, Money::ZERO));
        assert!(overview(&plan(), Month::default()).has_plan);
    }

    #[test]
    fn a_plan_that_meets_its_targets_has_no_hints() {
        assert_eq!(hints_of(&plan()), []);
    }

    /// Payees with an amount every month on the 10th, April to September. The last one came in August.
    fn with_bookings(mut plan: Plan, payees: &[(&str, f64)]) -> Plan {
        let last = payees.len() - 1;
        let mut id = 0;
        for month in 4..=9 {
            for (index, (payee, euros)) in payees.iter().enumerate() {
                if month < 9 || index < last {
                    id += 1;
                    plan.bookings.push(Booking {
                        id,
                        account_id: 1,
                        day: day(&format!("2026-{month:02}-10")),
                        amount: amount(-euros),
                        currency: "EUR".to_string(),
                        counterparty: Some(payee.to_string()),
                        ..Default::default()
                    });
                }
            }
        }
        // other bookings show that the account is known until today
        plan.bookings.push(Booking { id: 99, account_id: 1, day: day("2026-09-29"), ..Default::default() });
        plan.found = Default::default();
        plan
    }

    #[test]
    fn bookings_that_do_not_fit_the_plan_are_named_in_one_hint_per_kind() {
        let cost = |name: &str, euros: f64| BudgetItem { name: name.to_string(), ..item(ItemKind::Expense, euros) };
        let mut plan = plan();
        plan.items[1].data.amount = amount(560.0);
        let more = [cost("Music", 11.0), cost("Cloud", 15.0), cost("Gym", 14.0)];
        plan.items.extend((4..).zip(more).map(Row::from));
        let payees = [("Music", 13.0), ("Cloud", 14.99), ("Paper", 30.0), ("Games", 8.0), ("Gym", 14.0)];
        let plan = with_bookings(plan, &payees);
        assert_eq!(
            hints_of(&plan),
            [
                warn("Expected, but not booked: Gym (14.00 €, 2026-09-10)."),
                warn("The bank books other amounts than planned: Music 13.00 € instead of 11.00 €."),
                info("2 recurring payments are not in the plan, 38.00 € a month: Paper, Games."),
            ]
        );
    }

    #[test]
    fn a_hint_names_only_a_few_payments() {
        let payees = [("Ant", 5.0), ("Bee", 50.0), ("Cat", 9.0), ("Dog", 20.0), ("Elk", 7.0)];
        let hints = hints_of(&with_bookings(plan(), &payees));
        assert_eq!(
            hints,
            [info("5 recurring payments are not in the plan, 91.00 € a month: Bee, Dog, Cat and 2 more.")]
        );
        // without a budget, nothing is missing in it
        let empty = Plan { items: Vec::new(), ..plan() };
        assert!(hints_of(&with_bookings(empty, &payees)).iter().all(|(_, text)| !text.contains("recurring")));
    }

    #[test]
    fn missed_targets_are_warnings_with_amounts() {
        let mut plan = plan();
        plan.items[1].data.amount = amount(1000.0);
        plan.items[2].data.amount = amount(125.0);
        plan.assets = rows(vec![Asset { group: "tech".to_string(), value: amount(4000.0), ..Default::default() }]);
        assert_eq!(
            hints_of(&plan),
            [
                warn("The plan for 2026-09 does not work out: 125.00 € more is planned than comes in."),
                warn("You save 12.5 % of your income, the target is 30 %: 175.00 € a month is missing."),
                warn("The emergency fund covers 6 months, the target is 10: 4,000.00 € is missing."),
                warn("Things that lose value: 40 % (4,000.00 €) is above the limit of 30 %."),
            ]
        );
    }

    #[test]
    fn missing_and_old_balances_are_named() {
        let mut plan = plan();
        plan.today = day("2026-12-01");
        plan.accounts.push(Row { id: 2, data: Account { name: "New".to_string(), ..Default::default() } });
        let expected = [warn("No balance yet: New."), warn("Balances older than 35 days: Savings (2026-09-30).")];
        assert_eq!(hints_of(&plan), expected);
    }

    #[test]
    fn the_allowance_is_mentioned_when_time_runs_out_or_it_is_used_up() {
        let mut plan = plan();
        let allowance = |granted: f64, used: f64| {
            let (granted, used) = (Some(amount(granted)), Some(amount(used)));
            rows(vec![TaxAllowance { year: 2026, granted, used, ..Default::default() }])
        };
        plan.tax_allowances = allowance(1000.0, 400.0);
        assert_eq!(hints_of(&plan), []);
        plan.today = day("2026-10-01");
        let unused = "Saver's allowance 2026: 600.00 € is unused and expires at the end of the year.";
        assert_eq!(hints_of(&plan), [info(unused)]);
        plan.tax_allowances = allowance(1000.0, 1000.0);
        assert_eq!(hints_of(&plan), []);
        plan.tax_allowances = allowance(1200.0, 1100.0);
        assert_eq!(
            hints_of(&plan),
            [
                warn("Saver's allowance 2026: 1,200.00 € is granted to banks, but only 1,000.00 € is allowed."),
                info("Saver's allowance 2026: capital income is 100.00 € above 1,000.00 € and is taxed."),
            ]
        );
        // last year's entries say nothing about this year
        plan.today = day("2027-10-01");
        plan.accounts[0].data.balances[0].date = plan.today;
        assert_eq!(hints_of(&plan), []);
    }

    #[test]
    fn the_account_for_bills_is_short_or_its_target_unknown() {
        let gap = ReserveGap { id: None, name: "Item".to_string(), problem: "no due date".to_string() };
        let known = ReserveView {
            date: day("2026-09-30"),
            account: Some("Bills".to_string()),
            pots: Vec::new(),
            next_refill: None,
            target: Some(amount(150.0)),
            at_least: amount(150.0),
            missing: Vec::new(),
            balance: Some(amount(100.0)),
            balance_date: None,
            difference: Some(amount(-50.0)),
            items: Vec::new(),
        };
        let unknown = ReserveView { target: None, missing: vec![gap.clone(), gap], ..known.clone() };
        let hint = |reserve: &ReserveView, difference: f64| {
            let reserve = ReserveView { difference: Some(amount(difference)), ..reserve.clone() };
            reserve_hint(&reserve).map(|hint| (hint.warning, hint.text))
        };
        assert_eq!(hint(&known, 0.0), None);
        let short = "Bills should hold 150.00 € for upcoming bills: 50.00 € is missing.";
        assert_eq!(hint(&known, -50.0), Some(warn(short)));
        let short = "Bills should hold at least 150.00 € for upcoming bills: at least 50.00 € is missing.";
        assert_eq!(hint(&unknown, -50.0), Some(warn(short)));
        let not_known = "Bills: what it should hold for upcoming bills is not known, because 2 details are missing.";
        assert_eq!(hint(&unknown, 10.0), Some(info(not_known)));
    }

    #[test]
    fn the_month_changes_the_budget_but_not_wealth() {
        let mut plan = plan();
        plan.items[1].data.valid_to = Some(day("2026-09-30"));
        plan.goals = rows(vec![
            Goal { text: "Done".to_string(), reached_at: Some(day("2026-01-01")), ..step() },
            Goal { text: "Next".to_string(), ..step() },
        ]);
        let (now, later) = (overview(&plan, plan.today.month()), overview(&plan, plan.today.month().add(1)));
        assert_eq!((now.totals.left, later.totals.left), (amount(100.0), amount(700.0)));
        assert_eq!(now.emergency_fund, later.emergency_fund);
        assert_eq!((now.net_worth, now.history), (later.net_worth, later.history));
        assert_eq!(later.next_goal.unwrap().goal.text, "Next");
    }

    fn step() -> Goal {
        Goal { kind: GoalKind::Step, ..Default::default() }
    }

    #[test]
    fn amounts_and_shares_are_easy_to_read() {
        assert_eq!(euros(Money(123_456_789)), "1,234,567.89 €");
        assert_eq!(euros(Money(-100_000)), "-1,000.00 €");
        assert_eq!(euros(Money(99_905)), "999.05 €");
        assert_eq!((percent(0.25), percent(0.2134)), ("25 %".to_string(), "21.3 %".to_string()));
    }

    #[test]
    fn the_demo_plan_adds_up_from_end_to_end() {
        let mut connection = test_connection();
        let demo: Value = serde_json::from_str(include_str!("../../../doc/examples/demo-plan.json")).unwrap();
        tools::run(&mut connection, "import_plan", json!({ "plan": demo })).unwrap();

        // the tool takes today from the clock, so only what does not depend on the day is fixed here
        let view = tools::run(&mut connection, "overview", json!({ "month": "2027-01" })).unwrap();
        let cents = |value: &Value| (value.as_f64().unwrap() * 100.0).round() as i64;
        let totals = &view["totals"];
        assert_eq!(view["has_plan"], true);
        assert_eq!(
            (cents(&totals["income"]), cents(&totals["expenses"]), cents(&totals["saving"])),
            (328_000, 159_847, 70_000)
        );
        assert_eq!(cents(&totals["left"]), 98_153);
        let areas: i64 = view["by_area"].as_array().unwrap().iter().map(|area| cents(&area["amount"])).sum();
        assert!((areas - 159_847).abs() <= 5);
        assert_eq!(cents(&view["net_worth"]), 3_656_962);
        let owned: i64 = ["liquid", "portfolio", "assets", "other"].iter().map(|name| cents(&view[*name])).sum();
        assert_eq!(cents(&view["net_worth"]), owned - cents(&view["debts"]));
        assert_eq!(view["history"].as_array().unwrap().last().unwrap()["month"], json!(Day::today().month()));
        assert_eq!(view["shared_accounts"][0]["name"], "Shared flat account");

        let plan = store::load(&mut connection, day("2027-01-01")).unwrap();
        let view = overview(&plan, plan.today.month());
        assert_eq!(view.next_goal.unwrap().goal.position, Some(4));
        assert_eq!((view.taxes.year, view.taxes.left), (2027, amount(1000.0)));
        let saving = "You save 21.3 % of your income, the target is 25 %: 120.00 € a month is missing.";
        assert!(view.hints.iter().any(|hint| hint.warning && hint.text == saving));
    }
}
