//! Goals, financial independence and forecasts.

use super::{
    budget,
    inputs::*,
    model::*,
    plan::*,
    store::Result,
    types::*,
    views::*,
    wealth::{
        self,
        Repayment,
    },
};

const MAX_YEARS: i32 = 60;
const PROJECTION_YEARS: [i32; 9] = [1, 2, 3, 5, 10, 15, 20, 25, 30];
const MIN_CHART_YEARS: i32 = 10;
const MAX_CHART_YEARS: i32 = 40;

/// The budget of a month in fractional cents, so that twelve months do not add up a rounding error.
struct Monthly {
    income: f64,
    expenses: f64,
    saving: f64,
}

impl Monthly {
    fn of(plan: &Plan, month: Month) -> Self {
        let sum = |kind: ItemKind| {
            budget::active(plan, month).filter(|item| item.kind == kind).map(|item| budget::monthly_share(item)).sum()
        };
        Monthly { income: sum(ItemKind::Income), expenses: sum(ItemKind::Expense), saving: sum(ItemKind::Saving) }
    }

    fn left(&self, saving: f64) -> f64 {
        self.income - self.expenses - saving
    }
}

// --- goals -------------------------------------------------------------------------------------------------------------

pub fn goals(plan: &Plan) -> GoalsView {
    let wealth = wealth::wealth(plan, plan.today);
    let of_kind = |kind: GoalKind| {
        plan.goals.iter().filter(|goal| goal.kind == kind).map(|goal| goal_view(goal, &wealth)).collect()
    };
    GoalsView {
        steps: of_kind(GoalKind::Step),
        yearly: of_kind(GoalKind::Yearly),
        milestones: of_kind(GoalKind::Milestone),
        rules: plan.settings.rules.clone(),
        fire: fire(plan, wealth.portfolio),
    }
}

/// Compare a goal with the figures of a day.
pub(super) fn goal_view(goal: &Row<Goal>, wealth: &WealthView) -> GoalView {
    let fund = &wealth.emergency_fund;
    let euros = |amount: Money| amount.cents() / 100.0;
    let current = goal.metric.and_then(|metric| match metric {
        Metric::Portfolio => Some(euros(wealth.portfolio)),
        Metric::NetWorth => Some(euros(wealth.net_worth)),
        Metric::EmergencyFund => Some(euros(fund.amount)),
        Metric::EmergencyFundMonths => fund.months,
        // a loan without a balance is not a loan that was paid off
        Metric::Debts => {
            let unknown = |account: &AccountView| {
                account.kind == AccountKind::Loan && !account.shared && account.balance.is_none()
            };
            (!wealth.accounts.iter().any(unknown)).then(|| euros(wealth.debts))
        }
    });
    let is_debt = goal.metric == Some(Metric::Debts);
    let measured = current.zip(goal.target);
    let met = measured.is_some_and(|(current, target)| if is_debt { current <= target } else { current >= target });
    let reached = met || goal.reached_at.is_some();

    let progress = measured.and_then(|(current, target)| match target {
        _ if met => Some(1.0),
        // what the debt once was is not known
        _ if is_debt => None,
        target if target > 0.0 => Some(round_share((current / target).clamp(0.0, 1.0))),
        _ => Some(0.0),
    });

    let missing = measured.and_then(|(current, target)| match goal.metric? {
        Metric::EmergencyFundMonths => Some(target * fund.monthly_need.cents() - fund.amount.cents()),
        Metric::Debts => None,
        _ => Some((target - current) * 100.0),
    });
    let due = goal.due_date.filter(|due| !reached && *due > wealth.date);
    let monthly_needed = missing
        .zip(due)
        .map(|(missing, due)| Money::from_cents(missing / f64::from(full_months(wealth.date, due).max(1))));

    GoalView { id: goal.id, goal: goal.data.clone(), current, progress, reached, monthly_needed }
}

fn full_months(from: Day, to: Day) -> i32 {
    let (start, end) = (from.month(), to.month());
    let months = (end.year() - start.year()) * 12 + end.number() - start.number();
    if from.add_months(months) > to {
        months - 1
    } else {
        months
    }
}

// --- financial independence --------------------------------------------------------------------------------------------

/// Value after some years: the start with yearly compounding, plus a year's savings at the end of each year.
fn growth(start: f64, monthly_saving: f64, rate: f64, years: i32) -> f64 {
    let factor = (1.0 + rate).powi(years);
    let yearly_savings = if rate == 0.0 { f64::from(years) } else { (factor - 1.0) / rate };
    start * factor + monthly_saving * 12.0 * yearly_savings
}

fn fire(plan: &Plan, portfolio: Money) -> FireView {
    let settings = &plan.settings;
    let budget = Monthly::of(plan, plan.today.month());
    let (rate, withdrawal_rate) = (settings.real_return, settings.withdrawal_rate);
    let this_year = plan.today.month().year();
    let start = portfolio.cents();

    let fire_number = budget.expenses * 12.0 / withdrawal_rate;
    let has_expenses = fire_number > 0.0;
    let years_left = (0..=MAX_YEARS)
        .filter(|_| has_expenses)
        .find(|years| growth(start, budget.saving, rate, *years) >= fire_number);
    let projection = PROJECTION_YEARS.map(|years| {
        let portfolio = growth(start, budget.saving, rate, years);
        let if_rest_saved = growth(start, budget.saving + budget.left(budget.saving).max(0.0), rate, years);
        FirePoint {
            years,
            year: this_year + years,
            portfolio: Money::from_cents(portfolio),
            yearly_withdrawal: Money::from_cents(portfolio * withdrawal_rate),
            portfolio_if_rest_saved: Money::from_cents(if_rest_saved),
        }
    });

    let age = settings.birth_year.map(|year| this_year - year);
    let coast_target = settings.coast_target.filter(|target| *target > Money::ZERO);
    let coast = age.zip(coast_target).map_or_else(Vec::new, |(now, target)| {
        let ages = settings.coast_ages.iter().filter(|age| **age > now);
        ages.map(|age| {
            let needed = target.cents() / (1.0 + rate).powi(age - now);
            let progress = round_share((start / needed).clamp(0.0, 1.0));
            CoastAge { age: *age, needed_today: Money::from_cents(needed), progress }
        })
        .collect()
    });
    let needed_settings = [("birth_year", age.is_none()), ("coast_target", coast_target.is_none())];

    FireView {
        portfolio,
        yearly_expenses: Money::from_cents(budget.expenses * 12.0),
        monthly_saving: Money::from_cents(budget.saving),
        withdrawal_rate,
        real_return: rate,
        fire_number: Money::from_cents(fire_number),
        fire_number_with_tax: Money::from_cents(fire_number / (1.0 - settings.capital_gains_tax)),
        progress: has_expenses.then(|| round_share(start / fire_number)),
        years_left,
        fire_year: years_left.map(|years| this_year + years),
        projection: projection.to_vec(),
        age,
        coast_target,
        coast,
        missing_settings: needed_settings
            .iter()
            .filter(|(_, missing)| *missing)
            .map(|(name, _)| name.to_string())
            .collect(),
    }
}

// --- forecast ----------------------------------------------------------------------------------------------------------

/// Month by month from today on. All savings are assumed to be invested in the portfolio, also those the budget puts
/// elsewhere. Liquid money and the rest stay as they are, loans are paid back as agreed, assets lose value at their rate.
pub fn forecast(plan: &Plan, input: ForecastInput) -> Result<ForecastView> {
    let start = plan.today.month();
    let budget = Monthly::of(plan, start);
    let saving = input.monthly_saving.map_or(budget.saving, Money::cents);
    let real_return = input.real_return.unwrap_or(plan.settings.real_return);
    if saving < 0.0 {
        return Err("monthly_saving must not be negative".to_string());
    }
    if !(-0.5..=0.5).contains(&real_return) {
        return Err("real_return must be a fraction between -0.5 and 0.5, e.g. 0.05".to_string());
    }

    let wealth = wealth::wealth(plan, plan.today);
    let portfolio = portfolio_path(wealth.portfolio, saving, real_return);
    let as_planned = portfolio_path(wealth.portfolio, budget.saving, real_return);
    let rest = rest_path(plan, &wealth);
    let first_month = |portfolio: &[f64], metric: Metric, target: Money| {
        let value = |month: usize| match metric {
            Metric::NetWorth => portfolio[month] + rest[month],
            _ => portfolio[month],
        };
        (0..portfolio.len()).find(|month| Money::from_cents(value(*month)) >= target)
    };

    let milestones = plan
        .goals
        .iter()
        .filter(|goal| goal.kind == GoalKind::Milestone && !goal_view(goal, &wealth).reached)
        .filter_map(|goal| Some((goal.text.clone(), goal.metric?, Money::from_euros(goal.target?))))
        .filter(|(_, metric, _)| matches!(metric, Metric::Portfolio | Metric::NetWorth));
    let asked = input.target.into_iter().flat_map(|target| {
        [("Portfolio", Metric::Portfolio), ("Net worth", Metric::NetWorth)]
            .map(|(label, metric)| (label.to_string(), metric, target))
    });
    let mut last_reached = 0;
    let targets = milestones
        .chain(asked)
        .map(|(label, metric, target)| {
            let reached = [&portfolio, &as_planned].map(|path| first_month(path, metric, target));
            for month in reached {
                last_reached = last_reached.max(month.unwrap_or(usize::MAX));
            }
            let [reached, reached_as_planned] = reached.map(|month| month.map(|month| start.add(month as i32)));
            ForecastTarget { label, metric, target, reached, reached_as_planned }
        })
        .collect();

    // December of this year, or of the next one if it is December already
    let first_year_end = if start.number() == 12 { 12 } else { 12 - start.number() as usize };
    let year_ends = (0..MAX_CHART_YEARS).map(|year| (year, first_year_end + 12 * year as usize));
    let shown = year_ends
        .take_while(|(year, month)| *year < MIN_CHART_YEARS || month.saturating_sub(12) < last_reached)
        .map(|(_, month)| month);
    let points = std::iter::once(0)
        .chain(shown)
        .map(|month| ForecastPoint {
            month: start.add(month as i32),
            portfolio: Money::from_cents(portfolio[month]),
            net_worth: Money::from_cents(portfolio[month] + rest[month]),
            portfolio_as_planned: Money::from_cents(as_planned[month]),
        })
        .collect();

    Ok(ForecastView {
        monthly_saving: Money::from_cents(saving),
        planned_monthly_saving: Money::from_cents(budget.saving),
        saving_rate: (budget.income > 0.0).then(|| round_share(saving / budget.income)),
        left: Money::from_cents(budget.left(saving)),
        real_return,
        targets,
        points,
    })
}

/// The portfolio in cents, now and after every month. Savings are added at the end of the month.
fn portfolio_path(start: Money, monthly_saving: f64, real_return: f64) -> Vec<f64> {
    let factor = (1.0 + real_return).powf(1.0 / 12.0);
    let next = |value: &f64| Some(value * factor + monthly_saving);
    std::iter::successors(Some(start.cents()), next).take(MAX_YEARS as usize * 12 + 1).collect()
}

/// Net worth without the portfolio in cents, now and after every month.
fn rest_path(plan: &Plan, wealth: &WealthView) -> Vec<f64> {
    let mut loans: Vec<Repayment> = plan
        .accounts
        .iter()
        .filter(|account| account.kind == AccountKind::Loan && !account.shared)
        .filter_map(|loan| Repayment::of(loan, plan.today))
        .collect();
    let unchanged = (wealth.liquid + wealth.other).cents();
    (0..=MAX_YEARS * 12)
        .map(|month| {
            let years = f64::from(month) / 12.0;
            let assets =
                plan.assets.iter().map(|asset| asset.value.cents() * (1.0 - asset.yearly_loss_rate).powf(years));
            let debts = loans.iter().map(|loan| loan.remaining);
            let value = unchanged + assets.sum::<f64>() - debts.sum::<f64>();
            loans.iter_mut().for_each(Repayment::advance);
            value
        })
        .collect()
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

    fn day(text: &str) -> Day {
        text.parse().unwrap()
    }

    fn euros(amount: f64) -> Money {
        Money::from_euros(amount)
    }

    fn rows<T>(entries: Vec<T>) -> Vec<Row<T>> {
        (1..).zip(entries).map(Row::from).collect()
    }

    fn item(kind: ItemKind, amount: f64) -> BudgetItem {
        BudgetItem { name: "Item".to_string(), kind, amount: euros(amount), ..Default::default() }
    }

    fn account(kind: AccountKind, amount: f64) -> Account {
        let balance = Balance { date: day("2026-01-01"), amount: euros(amount), source: "manual".to_string() };
        Account { name: format!("{kind} account"), kind, balances: vec![balance], ..Default::default() }
    }

    fn goal(metric: Metric, target: f64, due: Option<&str>) -> Goal {
        Goal {
            kind: GoalKind::Milestone,
            text: format!("{metric} {target}"),
            metric: Some(metric),
            target: Some(target),
            due_date: due.map(day),
            ..Default::default()
        }
    }

    /// 3000 in, 2000 out (1000 of it in an emergency), 600 saved; 10,000 in the depot, 4300 saved, 1000 of debts
    fn plan() -> Plan {
        Plan {
            today: day("2026-06-15"),
            items: rows(vec![
                item(ItemKind::Income, 3000.0),
                BudgetItem { covered_by_emergency_fund: true, ..item(ItemKind::Expense, 1000.0) },
                item(ItemKind::Expense, 1000.0),
                item(ItemKind::Saving, 600.0),
            ]),
            accounts: rows(vec![
                account(AccountKind::Depot, 10_000.0),
                Account { emergency_fund: true, ..account(AccountKind::Savings, 4300.0) },
                Account { monthly_payment: Some(euros(100.0)), ..account(AccountKind::Loan, -1000.0) },
            ]),
            ..Default::default()
        }
    }

    fn view(goal: Goal) -> GoalView {
        goal_view(&Row { id: 1, data: goal }, &wealth::wealth(&plan(), plan().today))
    }

    #[test]
    fn a_goal_is_measured_by_its_metric() {
        let portfolio = view(goal(Metric::Portfolio, 40_000.0, None));
        assert_eq!((portfolio.current, portfolio.progress, portfolio.reached), (Some(10_000.0), Some(0.25), false));
        let net_worth = view(goal(Metric::NetWorth, 13_300.0, None));
        assert_eq!((net_worth.current, net_worth.progress, net_worth.reached), (Some(13_300.0), Some(1.0), true));
        let months = view(goal(Metric::EmergencyFundMonths, 8.6, None));
        assert_eq!((months.current, months.progress, months.reached), (Some(4.3), Some(0.5), false));
    }

    #[test]
    fn debts_are_reached_from_above_and_have_no_progress_before() {
        let open = view(goal(Metric::Debts, 0.0, Some("2026-12-31")));
        assert_eq!((open.current, open.progress, open.reached), (Some(1000.0), None, false));
        assert_eq!(open.monthly_needed, None);
        assert!(view(goal(Metric::Debts, 1000.0, None)).reached);
    }

    #[test]
    fn a_loan_without_a_balance_is_not_paid_off() {
        let mut plan = plan();
        let loan = Account { name: "New loan".to_string(), kind: AccountKind::Loan, ..Default::default() };
        plan.accounts.push(Row { id: 99, data: loan });
        let of = |plan: &Plan| {
            let goal = Row { id: 1, data: goal(Metric::Debts, 5000.0, None) };
            goal_view(&goal, &wealth::wealth(plan, plan.today))
        };
        assert_eq!((of(&plan).current, of(&plan).reached), (None, false));
        // a joint loan does not count anyway
        plan.accounts.last_mut().unwrap().data.shared = true;
        assert!(of(&plan).reached);
    }

    #[test]
    fn a_goal_without_a_figure_is_ticked_off_by_hand() {
        let goal = Goal { text: "Tax return".to_string(), ..Default::default() };
        let open = view(goal.clone());
        assert_eq!((open.current, open.progress, open.reached), (None, None, false));
        assert!(view(Goal { reached_at: Some(day("2026-01-01")), ..goal }).reached);
    }

    #[test]
    fn what_is_missing_is_spread_over_the_full_months_left() {
        let needed = |metric, target, due| view(goal(metric, target, Some(due))).monthly_needed;
        assert_eq!(needed(Metric::Portfolio, 13_000.0, "2026-09-15"), Some(euros(1000.0)));
        assert_eq!(needed(Metric::Portfolio, 13_000.0, "2026-09-14"), Some(euros(1500.0)));
        assert_eq!(needed(Metric::Portfolio, 13_000.0, "2026-06-16"), Some(euros(3000.0)));
        assert_eq!(needed(Metric::Portfolio, 13_000.0, "2026-06-15"), None);
        assert_eq!(needed(Metric::Portfolio, 9_000.0, "2026-09-15"), None);
        // 6 x 1000 - 4300 in two months
        assert_eq!(needed(Metric::EmergencyFundMonths, 6.0, "2026-08-20"), Some(euros(850.0)));
    }

    #[test]
    fn an_empty_plan_has_no_way_to_independence() {
        let view = goals(&Plan::default());
        assert!(view.steps.is_empty() && view.yearly.is_empty() && view.milestones.is_empty());
        let fire = view.fire;
        assert_eq!((fire.fire_number, fire.progress, fire.years_left), (Money::ZERO, None, None));
        assert_eq!(fire.missing_settings, ["birth_year", "coast_target"]);
    }

    #[test]
    fn the_portfolio_grows_until_it_pays_the_expenses() {
        let mut plan = plan();
        plan.settings.real_return = 0.1;
        plan.settings.withdrawal_rate = 0.5;
        plan.settings.capital_gains_tax = 0.2;
        // 10,000, 18,200, 27,220, 37,142, 48,056.20 against 24,000 / 0.5
        let fire = goals(&plan).fire;
        assert_eq!((fire.yearly_expenses, fire.fire_number), (euros(24_000.0), euros(48_000.0)));
        assert_eq!(fire.fire_number_with_tax, euros(60_000.0));
        assert_eq!((fire.years_left, fire.fire_year), (Some(4), Some(2030)));
        assert_eq!(fire.progress, Some(0.208333));
        let second = &fire.projection[1];
        assert_eq!((second.year, second.portfolio, second.yearly_withdrawal), (2028, euros(27_220.0), euros(13_610.0)));
        // 400 more a month: 4800 x 2.1 on top
        assert_eq!(second.portfolio_if_rest_saved, euros(37_300.0));

        plan.settings.real_return = 0.0;
        assert_eq!(goals(&plan).fire.years_left, Some(6));
        plan.items.pop();
        assert_eq!(goals(&plan).fire.years_left, None);
    }

    #[test]
    fn yearly_expenses_do_not_multiply_a_rounded_month() {
        let mut plan = plan();
        plan.items = rows(vec![BudgetItem { interval_months: 12, ..item(ItemKind::Expense, 100.0) }]);
        assert_eq!(goals(&plan).fire.yearly_expenses, euros(100.0));
    }

    #[test]
    fn coasting_needs_less_the_more_time_is_left() {
        let mut plan = plan();
        plan.settings.birth_year = Some(1986);
        plan.settings.coast_target = Some(euros(12_100.0));
        plan.settings.coast_ages = vec![40, 41, 42];
        plan.settings.real_return = 0.1;
        let fire = goals(&plan).fire;
        assert_eq!((fire.age, fire.missing_settings.len()), (Some(40), 0));
        assert_eq!(
            fire.coast,
            [
                CoastAge { age: 41, needed_today: euros(11_000.0), progress: 0.909091 },
                CoastAge { age: 42, needed_today: euros(10_000.0), progress: 1.0 },
            ]
        );
    }

    fn with(monthly_saving: Option<f64>, real_return: f64, target: Option<f64>) -> ForecastInput {
        ForecastInput {
            monthly_saving: monthly_saving.map(euros),
            real_return: Some(real_return),
            target: target.map(euros),
        }
    }

    #[test]
    fn a_forecast_compares_with_the_plan() {
        let mut plan = plan();
        let reached = Goal { reached_at: Some(day("2026-01-01")), ..goal(Metric::Portfolio, 99_000.0, None) };
        plan.goals = rows(vec![goal(Metric::NetWorth, 15_200.0, None), goal(Metric::Debts, 0.0, None), reached]);
        let view = forecast(&plan, with(Some(900.0), 0.0, Some(11_800.0))).unwrap();

        assert_eq!((view.monthly_saving, view.planned_monthly_saving), (euros(900.0), euros(600.0)));
        assert_eq!((view.saving_rate, view.left), (Some(0.3), euros(100.0)));
        let targets: Vec<_> = view
            .targets
            .iter()
            .map(|target| (target.label.as_str(), target.reached.unwrap(), target.reached_as_planned.unwrap()))
            .map(|(label, reached, planned)| (label, reached.to_string(), planned.to_string()))
            .collect();
        let month = |text: &str| text.to_string();
        assert_eq!(
            targets,
            [
                // 13,300 + 1000 or 700 a month, as the loan falls by 100
                ("net_worth 15200", month("2026-08"), month("2026-09")),
                ("Portfolio", month("2026-08"), month("2026-09")),
                ("Net worth", month("2026-06"), month("2026-06")),
            ]
        );

        assert_eq!(view.points.len(), 11);
        assert_eq!(view.points[0].net_worth, euros(13_300.0));
        let december = &view.points[1];
        assert_eq!(december.month.to_string(), "2026-12");
        assert_eq!((december.portfolio, december.portfolio_as_planned), (euros(15_400.0), euros(13_600.0)));
        assert_eq!(december.net_worth, euros(19_300.0));
        // the loan is gone after ten months
        assert_eq!(view.points[2].net_worth - view.points[2].portfolio, euros(4300.0));
    }

    #[test]
    fn a_year_of_return_is_a_year_of_return() {
        let mut plan = plan();
        plan.today = day("2026-12-31");
        plan.accounts.truncate(1);
        plan.assets = rows(vec![Asset { value: euros(1000.0), yearly_loss_rate: 0.2, ..Default::default() }]);
        let view = forecast(&plan, with(Some(0.0), 0.05, None)).unwrap();
        let year = &view.points[1];
        assert_eq!((year.month.to_string(), year.portfolio), ("2027-12".to_string(), euros(10_500.0)));
        assert_eq!(year.net_worth, euros(11_300.0));
        assert!(view.targets.is_empty());
    }

    #[test]
    fn a_target_out_of_reach_has_no_month() {
        let view = forecast(&plan(), with(Some(0.0), 0.0, Some(11_000.0))).unwrap();
        assert_eq!((view.targets[0].reached, view.targets[0].reached_as_planned.is_some()), (None, true));
        assert_eq!(view.points.len(), 41);
        // 90,000 at 600 a month are 150 months, and the chart goes on until then
        let view = forecast(&plan(), with(None, 0.0, Some(100_000.0))).unwrap();
        assert_eq!(view.targets[0].reached.unwrap().to_string(), "2038-12");
        assert_eq!(view.points.last().unwrap().month.to_string(), "2038-12");
    }

    #[test]
    fn a_forecast_rejects_nonsense_but_copes_with_an_empty_plan() {
        assert!(forecast(&plan(), with(Some(-1.0), 0.05, None)).is_err());
        assert!(forecast(&plan(), with(None, 0.51, None)).is_err());
        let view = forecast(&Plan::default(), ForecastInput::default()).unwrap();
        assert_eq!((view.saving_rate, view.points.len()), (None, 11));
    }

    #[test]
    fn the_demo_plan_has_goals_in_order() {
        let mut connection = test_connection();
        let demo: serde_json::Value =
            serde_json::from_str(include_str!("../../../doc/examples/demo-plan.json")).unwrap();
        tools::run(&mut connection, "import_plan", json!({ "plan": demo })).unwrap();
        let plan = store::load(&mut connection, day("2027-01-01")).unwrap();

        let view = goals(&plan);
        assert_eq!((view.steps.len(), view.yearly.len(), view.milestones.len()), (5, 2, 3));
        let open: Vec<_> = view.steps.iter().filter(|step| !step.reached).map(|step| step.goal.position).collect();
        // the emergency fund covers 6.6 of 6 months
        assert_eq!(open, [Some(4), Some(5)]);
        // (32,000 - 24,705.05) / 11
        assert_eq!(view.yearly[0].monthly_needed, Some(euros(663.18)));
        assert!(view.fire.missing_settings.is_empty());

        let planned = forecast(&plan, ForecastInput::default()).unwrap();
        assert_eq!(planned.targets.len(), 2);
        assert!(planned.targets.iter().all(|target| target.reached.is_some()));
        assert!(planned.targets.iter().all(|target| target.reached == target.reached_as_planned));
    }
}
