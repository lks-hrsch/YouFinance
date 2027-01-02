//! Net worth, emergency fund and loans.

use std::cmp::Reverse;

use super::{
    budget,
    model::*,
    plan::*,
    types::*,
    views::*,
};

const COVERAGE_MONTHS: i32 = 12;
const MAX_LOAN_MONTHS: i32 = 600;
/// An account that starts with less than this part of everything is no gap in the history
const NEGLIGIBLE: f64 = 0.01;

/// What an account counts as, in display order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    Liquid,
    Portfolio,
    Debts,
    Other,
}

fn group(kind: AccountKind) -> Group {
    use AccountKind::*;
    match kind {
        Checking | Savings | MoneyMarket | Cash | P2p => Group::Liquid,
        Depot | Crypto => Group::Portfolio,
        Loan => Group::Debts,
        Other => Group::Other,
    }
}

/// The balances of a day added up.
#[derive(Default)]
struct Sums {
    liquid: Money,
    portfolio: Money,
    debts: Money,
    other: Money,
    shared: Money,
}

impl Sums {
    fn on(plan: &Plan, day: Day) -> Self {
        let mut sums = Sums::default();
        for account in &plan.accounts {
            let Some(balance) = account.balance_on(day) else { continue };
            match group(account.kind) {
                _ if account.shared => sums.shared += balance.amount,
                Group::Liquid => sums.liquid += balance.amount,
                Group::Portfolio => sums.portfolio += balance.amount,
                Group::Debts => sums.debts += -balance.amount,
                Group::Other => sums.other += balance.amount,
            }
        }
        sums
    }

    fn net_worth(&self, assets: Money) -> Money {
        self.liquid + self.portfolio - self.debts + self.other + assets
    }
}

/// Depots and crypto accounts, without joint ones.
pub(super) fn portfolio_on(plan: &Plan, day: Day) -> Money {
    Sums::on(plan, day).portfolio
}

pub fn account_view(account: &Row<Account>, day: Day) -> AccountView {
    let balance = account.balance_on(day);
    AccountView {
        id: account.id,
        name: account.name.clone(),
        kind: account.kind,
        institution: account.institution.clone(),
        balance: balance.map(|balance| balance.amount),
        balance_date: balance.map(|balance| balance.date),
        balance_source: balance.map(|balance| balance.source.clone()),
        emergency_fund: account.emergency_fund,
        shared: account.shared,
        hidden: account.hidden,
        closed: account.is_closed_on(day),
        interest_rate: account.interest_rate,
        monthly_payment: account.monthly_payment,
        payment_from: account.payment_from,
        note: account.note.clone(),
    }
}

fn outdated_before(day: Day) -> Day {
    day.add_days(-OUTDATED_AFTER_DAYS)
}

pub fn wealth(plan: &Plan, date: Day) -> WealthView {
    wealth_with(plan, date, &budget::totals(plan, date.month()))
}

/// For callers that already have the budget of the month of `date`.
pub(super) fn wealth_with(plan: &Plan, date: Day, totals: &BudgetTotals) -> WealthView {
    let sums = Sums::on(plan, date);
    let assets: Money = plan.assets.iter().map(|asset| asset.value).sum();
    let net_worth = sums.net_worth(assets);

    let mut accounts: Vec<_> = plan.accounts.iter().map(|account| account_view(account, date)).collect();
    accounts.sort_by_key(|account| {
        let size = account.balance.map(|balance| if account.kind == AccountKind::Loan { -balance } else { balance });
        (group(account.kind), Reverse(size))
    });
    let without_balance = accounts.iter().filter(|account| account.balance.is_none());
    let outdated = accounts
        .iter()
        .filter(|account| !account.closed)
        .filter_map(|account| {
            Some(OutdatedBalance {
                account_id: account.id,
                name: account.name.clone(),
                balance_date: account.balance_date?,
            })
        })
        .filter(|balance| balance.balance_date < outdated_before(date))
        .collect();

    WealthView {
        date,
        net_worth,
        portfolio: sums.portfolio,
        liquid: sums.liquid,
        other: sums.other,
        debts: sums.debts,
        assets,
        shared: sums.shared,
        without_balance: without_balance.map(|account| account.name.clone()).collect(),
        outdated,
        accounts,
        asset_list: plan.assets.iter().map(asset_view).collect(),
        yearly_loss: Money::from_cents(yearly_loss(plan)),
        ratios: ratios(plan, assets, net_worth, totals.income),
        emergency_fund: emergency_fund_with(plan, date, totals.emergency_need),
        history: history(plan, date),
        unknown_before: unknown_before(plan),
    }
}

fn asset_view(asset: &Row<Asset>) -> AssetView {
    AssetView {
        id: asset.id,
        name: asset.name.clone(),
        group: asset.group.clone(),
        value: asset.value,
        yearly_loss_rate: asset.yearly_loss_rate,
        yearly_loss: Money::from_cents(asset.value.cents() * asset.yearly_loss_rate),
        as_of: asset.as_of,
        note: asset.note.clone(),
    }
}

/// Fractional cents.
fn yearly_loss(plan: &Plan) -> f64 {
    plan.assets.iter().map(|asset| asset.value.cents() * asset.yearly_loss_rate).sum()
}

fn ratios(plan: &Plan, assets: Money, net_worth: Money, monthly_income: Money) -> Vec<Ratio> {
    let settings = &plan.settings;
    let ratio = |label: &str, amount: Money, whole: Money, limit: Option<f64>| {
        let share = amount.share_of(whole);
        let ok = share.zip(limit).map(|(share, limit)| share <= limit);
        Ratio { label: label.to_string(), amount, share, limit, ok }
    };
    let is_car = |asset: &&Row<Asset>| {
        let group = asset.group.trim().to_lowercase();
        group.starts_with("car") || group.starts_with("auto")
    };

    let mut ratios = vec![ratio("Things that lose value", assets, net_worth, settings.consumer_goods_max_share)];
    if plan.assets.iter().any(|asset| is_car(&asset)) {
        let cars = plan.assets.iter().filter(is_car).map(|asset| asset.value).sum();
        ratios.push(ratio("Cars", cars, net_worth, settings.cars_max_share));
    }
    let loss = Money::from_cents(yearly_loss(plan));
    let yearly_income = Money::from_cents(monthly_income.cents() * 12.0);
    ratios.push(ratio("Yearly loss of value", loss, yearly_income, settings.yearly_loss_max_share));
    ratios
}

pub fn emergency_fund(plan: &Plan, date: Day) -> EmergencyFundView {
    emergency_fund_with(plan, date, budget::totals(plan, date.month()).emergency_need)
}

fn emergency_fund_with(plan: &Plan, date: Day, monthly_need: Money) -> EmergencyFundView {
    let accounts = plan
        .accounts
        .iter()
        .filter(|account| account.emergency_fund && !account.shared)
        .filter_map(|account| Some((account.name.clone(), account.balance_on(date)?.amount)));
    // a position is part of its depot: if the whole depot is in the fund, its positions already are
    let has_to_be_added = |position: &&Row<Position>| {
        let depot = plan.account(position.account_id);
        position.emergency_fund && depot.is_some_and(|depot| !depot.emergency_fund && !depot.shared)
    };
    let name = |id: i32| plan.security(id).map(|security| security.name.clone()).unwrap_or_default();
    let positions = plan.positions.iter().filter(has_to_be_added);
    let positions = positions.map(|position| (name(position.security_id), position.value));
    let parts: Vec<(String, Money)> = accounts.chain(positions).collect();
    let amount: Money = parts.iter().map(|(_, amount)| *amount).sum();
    let mut sources: Vec<Slice> =
        parts.into_iter().map(|(label, part)| Slice { label, amount: part, share: part.share_of(amount) }).collect();
    sources.sort_by_key(|source| Reverse(source.amount));

    let need = (monthly_need > Money::ZERO).then(|| monthly_need.cents());
    let target_months = plan.settings.emergency_fund_target_months;
    let step = |months: i32, need: f64| {
        let needed = need * f64::from(months);
        let filled = round_share((amount.cents() / needed).clamp(0.0, 1.0));
        CoverageStep { months, amount: Money::from_cents(needed), filled }
    };
    EmergencyFundView {
        amount,
        monthly_need,
        months: need.map(|need| (amount.cents() / need * 100.0).round() / 100.0),
        target_months,
        target_amount: need.zip(target_months).map(|(need, months)| Money::from_cents(need * months)),
        sources,
        steps: need.map_or_else(Vec::new, |need| (1..=COVERAGE_MONTHS).map(|months| step(months, need)).collect()),
    }
}

/// Accounts that held money before their first known balance, so that the months before are too low or too high. Joint
/// accounts do not count, nothing is missing without them.
fn unknown_before(plan: &Plan) -> Vec<AccountStart> {
    let missing = |first: &Balance| {
        let sums = Sums::on(plan, first.date);
        let everything = sums.liquid + sums.portfolio + sums.debts + sums.other;
        first.amount.cents().abs() > everything.cents().abs() * NEGLIGIBLE
    };
    let mut starts: Vec<_> = plan
        .accounts
        .iter()
        .filter(|account| !account.shared)
        .filter_map(|account| {
            let first = account.balances.first().filter(|first| missing(first))?;
            Some(AccountStart { account_id: account.id, name: account.name.clone(), from: first.date })
        })
        .collect();
    starts.sort_by_key(|start| Reverse(start.from));
    starts
}

/// Each month end since the first balance. What things were worth in the past is not known, so they are left out.
fn history(plan: &Plan, date: Day) -> Vec<WealthPoint> {
    let counted = plan.accounts.iter().filter(|account| !account.shared);
    let Some(first) = counted.filter_map(|account| Some(account.balances.first()?.date)).min() else {
        return Vec::new();
    };
    let complete_from = unknown_before(plan).first().map(|start| start.from);

    let mut points: Vec<WealthPoint> = (0..)
        .map(|back| date.month().add(-back))
        .map(|month| (month, month.last().min(date)))
        .take_while(|(_, day)| *day >= first)
        .map(|(month, day)| {
            let sums = Sums::on(plan, day);
            WealthPoint {
                month,
                without_assets: sums.net_worth(Money::ZERO),
                portfolio: sums.portfolio,
                debts: sums.debts,
                incomplete: complete_from.is_some_and(|from| from > day),
            }
        })
        .collect();
    points.reverse();
    points
}

/// A loan month by month, starting at the current month with its latest balance.
pub(super) struct Repayment {
    pub month: Month,
    /// Fractional cents, positive
    pub remaining: f64,
    interest: f64,
    interest_rate: f64,
    payment: Option<f64>,
    payment_from: Month,
}

impl Repayment {
    /// `None` without a balance.
    pub fn of(loan: &Account, today: Day) -> Option<Self> {
        Some(Repayment {
            month: today.month(),
            remaining: -loan.balance_on(today)?.amount.cents(),
            interest: 0.0,
            interest_rate: loan.interest_rate.unwrap_or_default(),
            payment: loan.monthly_payment.filter(|payment| *payment > Money::ZERO).map(Money::cents),
            payment_from: loan.payment_from.unwrap_or(today).month(),
        })
    }

    /// Go on by a month: interest on the rest, then the payment. A loan without a payment stays as it is, because nobody
    /// knows how it goes on.
    pub fn advance(&mut self) {
        self.month = self.month.add(1);
        let Some(payment) = self.payment.filter(|_| self.remaining > 0.0) else { return };
        let interest = self.remaining * self.interest_rate / 12.0;
        self.interest += interest;
        self.remaining += interest;
        if self.month >= self.payment_from {
            self.remaining -= payment;
        }
        if self.remaining <= 0.5 {
            self.remaining = 0.0;
        }
    }
}

struct Payoff {
    months: i32,
    month: Month,
    interest: f64,
    schedule: Vec<LoanPoint>,
}

/// `None` if the loan is never paid off.
fn payoff(mut loan: Repayment) -> Option<Payoff> {
    let mut schedule = Vec::new();
    for months in 0..=MAX_LOAN_MONTHS {
        if loan.remaining <= 0.0 {
            return Some(Payoff { months, month: loan.month, interest: loan.interest, schedule });
        }
        loan.payment?;
        loan.advance();
        if loan.month.number() == 12 || loan.remaining <= 0.0 {
            schedule.push(LoanPoint { month: loan.month, remaining: Money::from_cents(loan.remaining) });
        }
    }
    None
}

pub fn loans(plan: &Plan) -> LoansView {
    let mut loans: Vec<LoanView> = plan
        .accounts
        .iter()
        .filter(|account| account.kind == AccountKind::Loan)
        .map(|account| loan_view(account, plan.today))
        .collect();
    loans.sort_by_key(|loan| Reverse(loan.remaining));
    LoansView { total: Sums::on(plan, plan.today).debts, loans }
}

fn loan_view(loan: &Row<Account>, today: Day) -> LoanView {
    let balance = loan.balance_on(today);
    let payoff = Repayment::of(loan, today).and_then(payoff);
    LoanView {
        account_id: loan.id,
        name: loan.name.clone(),
        institution: loan.institution.clone(),
        shared: loan.shared,
        remaining: balance.map(|balance| -balance.amount),
        balance_date: balance.map(|balance| balance.date),
        interest_rate: loan.interest_rate,
        monthly_payment: loan.monthly_payment,
        payment_from: loan.payment_from,
        months_left: payoff.as_ref().map(|payoff| payoff.months),
        paid_off: payoff.as_ref().filter(|payoff| payoff.months > 0).map(|payoff| payoff.month),
        interest_until_end: payoff.as_ref().map(|payoff| Money::from_cents(payoff.interest)),
        schedule: payoff.map_or_else(Vec::new, |payoff| payoff.schedule),
        note: loan.note.clone(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{
        database::test_connection,
        planning::{
            store,
            tools,
        },
    };

    const TODAY: &str = "2026-06-15";

    fn day(text: &str) -> Day {
        text.parse().unwrap()
    }

    fn euros(amount: f64) -> Money {
        Money::from_euros(amount)
    }

    fn account(name: &str, kind: AccountKind, balances: &[(&str, f64)]) -> Account {
        let balances = balances.iter().map(|(date, amount)| Balance {
            date: day(date),
            amount: euros(*amount),
            source: "manual".to_string(),
        });
        Account { name: name.to_string(), kind, balances: balances.collect(), ..Default::default() }
    }

    fn asset(group: &str, value: f64, yearly_loss_rate: f64) -> Asset {
        Asset {
            name: group.to_string(),
            group: group.to_string(),
            value: euros(value),
            yearly_loss_rate,
            ..Default::default()
        }
    }

    fn item(kind: ItemKind, amount: f64) -> BudgetItem {
        BudgetItem { name: "Item".to_string(), kind, amount: euros(amount), ..Default::default() }
    }

    fn rows<T>(entries: Vec<T>) -> Vec<Row<T>> {
        (1..).zip(entries).map(Row::from).collect()
    }

    fn plan(accounts: Vec<Account>) -> Plan {
        Plan { today: day(TODAY), accounts: rows(accounts), ..Default::default() }
    }

    #[test]
    fn an_empty_plan_is_worth_nothing() {
        let view = wealth(&Plan::default(), day(TODAY));
        assert_eq!(view.net_worth, Money::ZERO);
        assert!(view.history.is_empty() && view.accounts.is_empty() && view.emergency_fund.steps.is_empty());
        assert_eq!(view.emergency_fund.months, None);
        assert!(view.ratios.iter().all(|ratio| ratio.share.is_none() && ratio.ok.is_none()));
        assert_eq!(loans(&Plan::default()), LoansView { total: Money::ZERO, loans: Vec::new() });
    }

    #[test]
    fn joint_accounts_are_listed_but_never_counted() {
        let joint =
            Account { shared: true, emergency_fund: true, ..account("Joint", AccountKind::Savings, &[(TODAY, 900.0)]) };
        let joint_loan = Account { shared: true, ..account("Joint loan", AccountKind::Loan, &[(TODAY, -5000.0)]) };
        let mut plan = plan(vec![
            account("Loan", AccountKind::Loan, &[(TODAY, -300.0)]),
            account("Small", AccountKind::P2p, &[(TODAY, 20.0)]),
            account("Depot", AccountKind::Depot, &[("2026-06-01", 1000.0), ("2026-06-20", 9999.0)]),
            account("Large", AccountKind::Cash, &[(TODAY, 50.0)]),
            account("Claim", AccountKind::Other, &[(TODAY, 7.0)]),
            account("New", AccountKind::Checking, &[]),
            joint,
            joint_loan,
        ]);
        plan.assets = rows(vec![asset("tech", 100.0, 0.3)]);

        let view = wealth(&plan, day(TODAY));
        assert_eq!((view.liquid, view.portfolio, view.debts), (euros(70.0), euros(1000.0), euros(300.0)));
        assert_eq!((view.other, view.assets, view.shared), (euros(7.0), euros(100.0), euros(-4100.0)));
        assert_eq!(view.net_worth, euros(877.0));
        assert_eq!(view.emergency_fund.amount, Money::ZERO);
        let names: Vec<_> = view.accounts.iter().map(|account| account.name.as_str()).collect();
        assert_eq!(names, ["Joint", "Large", "Small", "New", "Depot", "Joint loan", "Loan", "Claim"]);
        assert_eq!(view.without_balance, ["New"]);

        let loans = loans(&plan);
        assert_eq!((loans.total, loans.loans.len()), (euros(300.0), 2));
    }

    #[test]
    fn a_balance_is_outdated_after_35_days() {
        let plan = plan(vec![
            account("Fresh", AccountKind::Checking, &[("2026-05-11", 1.0)]),
            account("Old", AccountKind::Checking, &[("2026-05-10", 1.0)]),
        ]);
        let old = OutdatedBalance { account_id: 2, name: "Old".to_string(), balance_date: day("2026-05-10") };
        assert_eq!(wealth(&plan, day(TODAY)).outdated, [old]);
    }

    #[test]
    fn a_position_counts_for_the_emergency_fund_but_only_once() {
        let flagged = |account: Account| Account { emergency_fund: true, ..account };
        let mut plan = plan(vec![
            flagged(account("Savings", AccountKind::Savings, &[(TODAY, 1500.0)])),
            account("Depot", AccountKind::Depot, &[(TODAY, 5000.0)]),
            flagged(account("Safe depot", AccountKind::Depot, &[(TODAY, 800.0)])),
        ]);
        plan.securities = rows(vec![Security { name: "Money market fund".to_string(), ..Default::default() }]);
        let position = |account_id: i32, value: f64, emergency_fund: bool| Position {
            account_id,
            security_id: 1,
            value: euros(value),
            emergency_fund,
            ..Default::default()
        };
        plan.positions = rows(vec![position(2, 2000.0, true), position(2, 3000.0, false), position(3, 800.0, true)]);
        plan.items = rows(vec![
            BudgetItem { covered_by_emergency_fund: true, split_by: 2.0, ..item(ItemKind::Expense, 2000.0) },
            BudgetItem { covered_by_emergency_fund: true, paid_by: Some("x".into()), ..item(ItemKind::Expense, 70.0) },
            item(ItemKind::Expense, 400.0),
        ]);
        plan.settings.emergency_fund_target_months = Some(6.0);

        let view = wealth(&plan, day(TODAY));
        assert_eq!(view.net_worth, euros(7300.0));
        let fund = view.emergency_fund;
        assert_eq!(fund, emergency_fund(&plan, day(TODAY)));
        assert_eq!((fund.amount, fund.monthly_need, fund.months), (euros(4300.0), euros(1000.0), Some(4.3)));
        assert_eq!(fund.target_amount, Some(euros(6000.0)));
        let sources: Vec<_> = fund.sources.iter().map(|source| (source.label.as_str(), source.amount)).collect();
        assert_eq!(
            sources,
            [("Money market fund", euros(2000.0)), ("Savings", euros(1500.0)), ("Safe depot", euros(800.0))]
        );
        assert_eq!(fund.steps.len(), 12);
        assert_eq!((fund.steps[3].amount, fund.steps[3].filled), (euros(4000.0), 1.0));
        assert_eq!((fund.steps[4].amount, fund.steps[4].filled), (euros(5000.0), 0.86));
    }

    #[test]
    fn limits_compare_with_net_worth_and_yearly_income() {
        let mut plan = plan(vec![account("Savings", AccountKind::Savings, &[(TODAY, 7000.0)])]);
        plan.assets = rows(vec![asset("Cars", 2000.0, 0.15), asset("tech", 1000.0, 0.3)]);
        plan.items = rows(vec![item(ItemKind::Income, 1000.0)]);
        plan.settings.consumer_goods_max_share = Some(0.3);
        plan.settings.cars_max_share = Some(0.1);

        let ratios = wealth(&plan, day(TODAY)).ratios;
        let found: Vec<_> = ratios.iter().map(|ratio| (ratio.amount, ratio.share, ratio.ok)).collect();
        assert_eq!(
            found,
            [
                (euros(3000.0), Some(0.3), Some(true)),
                (euros(2000.0), Some(0.2), Some(false)),
                (euros(600.0), Some(0.05), None),
            ]
        );

        plan.assets.remove(0);
        plan.accounts[0].data.balances[0].amount = euros(-1000.0);
        let ratios = wealth(&plan, day(TODAY)).ratios;
        assert_eq!(ratios.len(), 2);
        assert_eq!((ratios[0].share, ratios[0].ok), (None, None));
    }

    #[test]
    fn the_history_starts_with_the_first_balance_and_marks_gaps() {
        let mut plan = plan(vec![
            account(
                "Savings",
                AccountKind::Savings,
                &[("2026-03-31", 100.0), ("2026-05-02", 150.0), ("2026-06-20", 999.0)],
            ),
            account("Depot", AccountKind::Depot, &[("2026-05-31", 1000.0)]),
            Account { shared: true, ..account("Joint", AccountKind::Checking, &[("2026-06-01", 5.0)]) },
        ]);
        plan.assets = rows(vec![asset("tech", 10.0, 0.3)]);
        let history = wealth(&plan, day(TODAY)).history;
        let found: Vec<_> =
            history.iter().map(|point| (point.month.to_string(), point.without_assets, point.incomplete)).collect();
        assert_eq!(
            found,
            [
                ("2026-03".to_string(), euros(100.0), true),
                ("2026-04".to_string(), euros(100.0), true),
                ("2026-05".to_string(), euros(1150.0), false),
                ("2026-06".to_string(), euros(1150.0), false),
            ]
        );
        let view = wealth(&plan, day(TODAY));
        assert_eq!(view.net_worth, euros(1160.0));
        let start = |id, name: &str, from| AccountStart { account_id: id, name: name.to_string(), from: day(from) };
        assert_eq!(view.unknown_before, [start(2, "Depot", "2026-05-31"), start(1, "Savings", "2026-03-31")]);

        plan.accounts[0].data.balances[0].date = day("1998-01-01");
        let history = wealth(&plan, day(TODAY)).history;
        assert_eq!((history.len(), history[0].month.to_string()), (28 * 12 + 6, "1998-01".to_string()));
    }

    #[test]
    fn an_account_that_started_empty_leaves_no_gap() {
        let plan = plan(vec![
            account("Old", AccountKind::Checking, &[("2024-01-31", 50.0)]),
            account("New", AccountKind::Savings, &[("2026-05-02", 0.0), ("2026-05-03", 20.0)]),
            account("Small change", AccountKind::Cash, &[("2026-05-31", 0.7)]),
        ]);
        let view = wealth(&plan, day(TODAY));
        assert!(view.history.iter().all(|point| !point.incomplete));
        assert_eq!(view.unknown_before.len(), 1);
    }

    #[test]
    fn an_account_left_empty_long_ago_is_closed_and_not_outdated() {
        let plan = plan(vec![
            account("Closed", AccountKind::Checking, &[("2024-01-31", 50.0), ("2024-12-17", 0.0)]),
            account("Just empty", AccountKind::Checking, &[("2026-06-01", 0.0)]),
            account("Forgotten", AccountKind::Checking, &[("2024-12-17", 1.0)]),
        ]);
        let view = wealth(&plan, day(TODAY));
        let closed: Vec<_> = view.accounts.iter().filter(|account| account.closed).map(|account| &account.name).collect();
        assert_eq!(closed, ["Closed"]);
        let outdated: Vec<_> = view.outdated.iter().map(|balance| &balance.name).collect();
        assert_eq!(outdated, ["Forgotten"]);
    }

    #[test]
    fn the_history_goes_back_to_the_first_booking() {
        let mut connection = test_connection();
        let mut run = |tool: &str, input| tools::run(&mut connection, tool, input).unwrap();
        run("set_account", json!({ "name": "Main", "kind": "checking" }));
        run("set_balance", json!({ "account": "Main", "amount": 70, "date": "2026-06-10" }));
        let booking = |date, amount| json!({ "date": date, "amount": amount, "counterparty": "Someone" });
        let bookings =
            [booking("2026-02-10", 100.0), booking("2026-04-20", -40.0), booking("2026-06-10", 10.0)];
        run("import_transactions", json!({ "account": "Main", "transactions": bookings }));

        let plan = store::load(&mut connection, day(TODAY)).unwrap();
        let history = wealth(&plan, day(TODAY)).history;
        let found: Vec<_> = history.iter().map(|point| (point.month.to_string(), point.without_assets)).collect();
        let expected = [("2026-02", 100.0), ("2026-03", 100.0), ("2026-04", 60.0), ("2026-05", 60.0), ("2026-06", 70.0)];
        assert_eq!(found, expected.map(|(month, amount)| (month.to_string(), euros(amount))));
        assert!(history.iter().all(|point| !point.incomplete));
    }

    fn loan(balance: f64, rate: f64, payment: f64, from: Option<&str>) -> LoanView {
        let loan = Account {
            interest_rate: Some(rate),
            monthly_payment: Some(euros(payment)),
            payment_from: from.map(day),
            ..account("Loan", AccountKind::Loan, &[(TODAY, balance)])
        };
        loans(&plan(vec![loan])).loans.remove(0)
    }

    #[test]
    fn a_loan_is_paid_off_with_interest_on_the_rest() {
        // 1000 + 10 - 500 = 510, + 5.10 - 500 = 15.10, + 0.151 and the last payment
        let view = loan(-1000.0, 0.12, 500.0, None);
        assert_eq!((view.months_left, view.interest_until_end), (Some(3), Some(euros(15.25))));
        assert_eq!(view.paid_off.unwrap().to_string(), "2026-09");
        assert_eq!(view.schedule, [LoanPoint { month: view.paid_off.unwrap(), remaining: Money::ZERO }]);

        // 10 + 10.10 in July and August, then 10.201 - 600 and 4.303 with the last payment
        let later = loan(-1000.0, 0.12, 600.0, Some("2026-09-20"));
        assert_eq!((later.months_left, later.interest_until_end), (Some(4), Some(euros(34.60))));
    }

    #[test]
    fn the_schedule_has_every_year_end_and_the_payoff_month() {
        let schedule = loan(-1000.0, 0.0, 50.0, None).schedule;
        let found: Vec<_> = schedule.iter().map(|point| (point.month.to_string(), point.remaining)).collect();
        assert_eq!(
            found,
            [
                ("2026-12".to_string(), euros(700.0)),
                ("2027-12".to_string(), euros(100.0)),
                ("2028-02".to_string(), Money::ZERO),
            ]
        );
    }

    #[test]
    fn a_loan_that_never_ends_has_no_payoff() {
        for view in [loan(-1000.0, 0.12, 0.0, None), loan(-1000.0, 0.12, 10.0, None)] {
            assert_eq!((view.months_left, view.paid_off, view.interest_until_end), (None, None, None));
            assert!(view.schedule.is_empty());
        }
        let done = loan(0.0, 0.12, 50.0, None);
        assert_eq!((done.months_left, done.paid_off, done.interest_until_end), (Some(0), None, Some(Money::ZERO)));
    }

    #[test]
    fn the_demo_plan_adds_up() {
        let mut connection = test_connection();
        let demo: serde_json::Value =
            serde_json::from_str(include_str!("../../../doc/examples/demo-plan.json")).unwrap();
        tools::run(&mut connection, "import_plan", json!({ "plan": demo })).unwrap();
        let plan = store::load(&mut connection, day("2027-01-01")).unwrap();

        let view = wealth(&plan, plan.today);
        assert_eq!((view.liquid, view.portfolio), (euros(10988.88), euros(24705.05)));
        assert_eq!((view.debts, view.assets, view.shared), (euros(4574.31), euros(5450.0), euros(312.40)));
        assert_eq!(view.net_worth, euros(36569.62));
        // savings account and the money market fund in the depot
        assert_eq!(view.emergency_fund.amount, euros(8050.40));
        assert_eq!(view.history.len(), 14);
        assert!(view.history.iter().all(|point| !point.incomplete));
        assert!(view.without_balance.is_empty() && view.outdated.is_empty());
        assert_eq!(loans(&plan).loans[0].paid_off.unwrap().to_string(), "2030-04");
    }
}
