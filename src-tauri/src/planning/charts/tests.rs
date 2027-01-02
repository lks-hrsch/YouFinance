use super::*;
use crate::{
    database::test_connection,
    planning::{
        model::*,
        store,
        tools,
    },
};

fn euros(amount: f64) -> Money {
    Money::from_euros(amount)
}

fn month(text: &str) -> Month {
    text.parse().unwrap()
}

/// Every drawing has to become a picture.
fn summary(drawing: Result<Drawing>) -> String {
    let drawing = drawing.unwrap();
    assert!(drawing.canvas.png().unwrap().starts_with(b"\x89PNG"));
    drawing.summary
}

fn problem(drawing: Result<Drawing>) -> String {
    drawing.err().unwrap()
}

fn slices(parts: &[(&str, f64)]) -> Vec<Slice> {
    parts.iter().map(|(label, amount)| Slice { label: label.to_string(), amount: euros(*amount), share: None }).collect()
}

fn budget_view(income: f64, costs: &[(&str, f64)], saving: f64) -> BudgetView {
    let expenses: f64 = costs.iter().map(|(_, amount)| amount).sum();
    BudgetView {
        month: month("2027-01"),
        totals: BudgetTotals {
            income: euros(income),
            expenses: euros(expenses),
            saving: euros(saving),
            left: euros(income - expenses - saving),
            ..BudgetTotals::default()
        },
        income: vec![],
        expenses: vec![],
        savings: vec![],
        paid_by_others: vec![],
        by_area: slices(costs),
        by_cost_type: slices(costs),
        upcoming_changes: vec![],
    }
}

#[test]
fn expenses_name_the_largest_area() {
    let view = budget_view(3000.0, &[("housing", 712.5), ("food", 400.0), ("pets", 1.0)], 0.0);
    assert_eq!(summary(expenses(&view)), "Housing is the largest block with 712.50 € of 1,113.50 € a month.");
    assert_eq!(problem(expenses(&budget_view(3000.0, &[], 0.0))), "the budget has no expenses in January 2027");
}

#[test]
fn many_areas_with_long_names_still_make_a_chart() {
    let names: Vec<_> = (0..25).map(|index| format!("{index} <b>an area & its very long, much too long name</b>")).collect();
    let areas: Vec<_> = names.iter().enumerate().map(|(index, name)| (name.as_str(), 100.0 - index as f64)).collect();
    summary(expenses(&budget_view(3000.0, &areas, 0.0)));
}

#[test]
fn the_budget_says_what_is_left_or_not_covered() {
    let costs = [("Fixed costs", 800.0), ("Security", 200.0), ("Variable costs", 500.0)];
    assert_eq!(
        summary(income_used(&budget_view(2000.0, &costs, 300.0))),
        "Of 2,000.00 € a month, 1,500.00 € (75 %) are spent and 300.00 € (15 %) saved; 200.00 € are left."
    );
    assert!(summary(income_used(&budget_view(1600.0, &costs, 300.0))).ends_with("200.00 € a month are not covered."));
    assert!(summary(income_used(&budget_view(1000.0, &costs, 0.0))).ends_with("500.00 € a month are not covered."));
    assert!(problem(income_used(&budget_view(0.0, &costs, 0.0))).contains("no income"));
}

fn costs_view(bills: &[(i32, f64)], unknown: &[&str]) -> YearlyCostsView {
    YearlyCostsView {
        month: month("2027-01"),
        bills: vec![],
        budgets: vec![],
        yearly_total: Money::ZERO,
        monthly_reserve: Money::ZERO,
        monthly_reserve_bills: Money::ZERO,
        by_area: vec![],
        calendar: bills
            .iter()
            .map(|(month, total)| CalendarMonth { month: *month, total: euros(*total), bills: vec![] })
            .collect(),
        due_date_unknown: unknown.iter().map(|name| name.to_string()).collect(),
    }
}

#[test]
fn yearly_costs_name_the_most_expensive_month() {
    let view = costs_view(&[(2, 27.54), (6, 99.99), (11, 71.64), (12, 1234.5)], &["Car tax", "Chimney sweep"]);
    assert_eq!(
        summary(yearly_costs(&view)),
        "December is the most expensive month with 1,234.50 € of 1,433.67 € a year."
    );
    let large: Vec<_> = (1..=12).map(|month| (month, 10_000.0 * f64::from(month))).collect();
    summary(yearly_costs(&costs_view(&large, &[])));
    assert!(problem(yearly_costs(&costs_view(&[], &["Car tax"]))).contains("due date"));
}

fn history(months: i32, net_worth: fn(f64) -> f64, portfolio: fn(f64) -> f64) -> WealthView {
    let history = (0..months)
        .map(|index| WealthPoint {
            month: month("2025-02").add(index),
            without_assets: euros(net_worth(f64::from(index))),
            portfolio: euros(portfolio(f64::from(index))),
            debts: Money::ZERO,
            incomplete: index < 2 && months > 3,
        })
        .collect();
    WealthView { history, ..wealth::wealth(&Plan::default(), month("2027-01").first()) }
}

#[test]
fn net_worth_is_compared_with_the_first_month() {
    let grown = history(24, |x| 20_000.0 + 500.0 * x, |x| 12_000.0 + 510.5 * x);
    assert_eq!(
        summary(net_worth(&grown)),
        "Net worth is 31,500.00 €, 10,500.00 € more than in April 2025. The portfolio is worth 23,741.50 €."
    );
    let shrunk = history(13, |x| -9_000.0 - 100.0 * x, |x| 400.0 + x * x);
    assert!(summary(net_worth(&shrunk)).contains("1,000.00 € less than in April 2025"));
    let things = WealthView { assets: euros(5.0), ..shrunk };
    assert!(summary(net_worth(&things)).starts_with("Net worth without the things you own is -10,200.00 €"));
}

#[test]
fn a_long_history_is_labelled_with_years() {
    let labels = |first, last| -> Vec<String> {
        time_labels(month(first), month(last)).into_iter().map(|(_, label)| label).collect()
    };
    assert_eq!(labels("2026-10", "2027-01"), ["Jan 2027", "Dec 2026", "Nov 2026", "Oct 2026"]);
    assert_eq!(labels("2020-04", "2027-01"), ["2027", "2025", "2023", "2021"]);
    assert_eq!(labels("2024-02", "2027-01"), ["2027", "2026", "2025"]);
    assert_eq!(labels("2027-01", "2027-01").len(), 1);
    assert!(labels("1950-01", "2027-01").len() <= 6);
}

#[test]
fn net_worth_needs_only_one_month() {
    let one = history(1, |_| 1_000_000.0, |_| 1_000_000.0);
    assert_eq!(summary(net_worth(&one)), "Net worth is 1,000,000.00 €. The portfolio is worth 1,000,000.00 €.");
    summary(net_worth(&history(3, |_| 0.0, |_| 0.0)));
    assert_eq!(problem(net_worth(&history(0, |_| 0.0, |_| 0.0))), "no balances recorded yet");
}

#[test]
fn the_emergency_fund_is_measured_in_months() {
    let fund = |amount: f64, need: f64, target: Option<f64>| EmergencyFundView {
        amount: euros(amount),
        monthly_need: euros(need),
        months: (need > 0.0).then(|| amount / need),
        target_months: target,
        target_amount: target.map(|target| euros(target * need)),
        ..EmergencyFundView::default()
    };
    assert_eq!(
        summary(emergency_fund(&fund(4200.0, 1000.0, Some(6.0)))),
        "4,200.00 € cover 4.2 months without income; 1,800.00 € are missing for the target of 6 months."
    );
    assert!(summary(emergency_fund(&fund(9500.0, 1000.0, Some(6.0)))).contains("reaches the target of 6 months"));
    assert!(summary(emergency_fund(&fund(0.0, 1000.0, None))).starts_with("0.00 € cover 0 months"));
    summary(emergency_fund(&fund(90_000.0, 1000.0, Some(6.0))));
    assert!(problem(emergency_fund(&fund(4200.0, 0.0, Some(6.0)))).contains("no essential expenses"));
}

fn goal(text: &str, current: Option<f64>, target: f64, metric: Option<Metric>) -> GoalView {
    let progress = current.map(|current| (current / target).clamp(0.0, 1.0));
    let goal = serde_json::from_value(serde_json::json!({ "kind": "milestone", "text": text, "target": target }));
    GoalView {
        id: 1,
        goal: Goal { metric, ..goal.unwrap() },
        current,
        progress,
        reached: progress == Some(1.0),
        monthly_needed: None,
    }
}

#[test]
fn milestones_name_the_next_one() {
    let goals = [
        goal("First 10,000 €", Some(24_000.0), 10_000.0, Some(Metric::Portfolio)),
        goal("50,000 € portfolio", Some(24_000.0), 50_000.0, Some(Metric::Portfolio)),
        goal("A year without work", Some(4.5), 12.0, Some(Metric::EmergencyFundMonths)),
        goal("Write a will", None, 1.0, None),
    ];
    assert_eq!(summary(milestones(&goals)), "1 of 4 milestones reached. Next: 50,000 € portfolio, at 48 %.");
    assert_eq!(summary(milestones(&goals[..1])), "1 of 1 milestones reached.");
    assert_eq!(problem(milestones(&[])), "no milestones entered yet");
}

/// Linear growth is enough here: the chart does not calculate.
fn forecast_view(monthly: f64, planned: f64, targets: &[f64]) -> ForecastView {
    let start = month("2027-01");
    let reached = |target: f64, monthly: f64| {
        let months = ((target - 20_000.0) / monthly).ceil();
        (months <= 720.0).then(|| start.add(months.max(0.0) as i32))
    };
    ForecastView {
        monthly_saving: euros(monthly),
        planned_monthly_saving: euros(planned),
        saving_rate: None,
        left: Money::ZERO,
        real_return: 0.05,
        targets: targets
            .iter()
            .map(|target| ForecastTarget {
                label: format!("{} € portfolio", target),
                metric: Metric::Portfolio,
                target: euros(*target),
                reached: reached(*target, monthly),
                reached_as_planned: reached(*target, planned),
            })
            .collect(),
        points: (0..=60)
            .map(|year| {
                let months = (year * 12 - 1).max(0);
                ForecastPoint {
                    month: start.add(months),
                    portfolio: euros(20_000.0 + monthly * f64::from(months)),
                    net_worth: Money::ZERO,
                    portfolio_as_planned: euros(20_000.0 + planned * f64::from(months)),
                }
            })
            .collect(),
    }
}

#[test]
fn a_forecast_compares_only_if_there_is_something_to_compare() {
    let targets = [10_000.0, 50_000.0, 100_000.0];
    assert_eq!(
        summary(forecast(&forecast_view(500.0, 500.0, &targets))),
        "With 500 € a month the portfolio reaches 50,000 € in January 2032."
    );
    assert_eq!(
        summary(forecast(&forecast_view(1000.0, 500.0, &targets))),
        "With 1,000 € a month the portfolio reaches 50,000 € in July 2029 instead of January 2032."
    );
    assert!(summary(forecast(&forecast_view(10.0, 500.0, &targets))).contains("does not reach 50,000 €"));
    // everything reached already
    assert!(summary(forecast(&forecast_view(500.0, 500.0, &targets[..1]))).contains("grows to"));
}

#[test]
fn a_forecast_needs_a_portfolio_or_savings() {
    let plan = Plan { today: "2027-01-01".parse().unwrap(), ..Plan::default() };
    let input = |monthly_saving| ChartInput { monthly_saving, ..json(r#"{"kind":"forecast"}"#) };
    assert!(chart(&plan, input(None)).err().unwrap().starts_with("nothing to forecast yet"));
    assert!(chart(&plan, input(Some(euros(50.0)))).unwrap().summary.starts_with("With 50 € a month"));
}

fn row(name: &str, amount: f64, unresolved: bool) -> BreakdownRow {
    BreakdownRow {
        name: name.to_string(),
        isin: None,
        ticker: None,
        country: None,
        sector: None,
        amount: euros(amount),
        share: amount / 10_000.0,
        unresolved,
        sources: vec![],
    }
}

#[test]
fn the_breakdown_says_what_it_does_not_know() {
    let mut view = BreakdownView {
        by: BreakdownBy::Company,
        total: euros(10_000.0),
        unresolved: euros(1_200.0),
        row_count: 1_203,
        found_count: 1_203,
        found_total: euros(10_000.0),
        rows: vec![
            row("Demo Emerging Markets Fund (holdings not imported)", 1_200.0, true),
            row("Apple", 900.0, false),
            row("SAP", 4.0, false),
        ],
        rest: euros(7_896.0),
        funds: vec![],
    };
    assert_eq!(
        summary(portfolio(&view)),
        "Apple is the largest part with 900.00 €, 9.0 % of 10,000.00 €. \
         The holdings behind 1,200.00 € are not known."
    );
    view.by = BreakdownBy::Fund;
    assert_eq!(summary(portfolio(&view)), "Apple is the largest part with 900.00 €, 9.0 % of 10,000.00 €.");
    view.total = Money::ZERO;
    assert_eq!(problem(portfolio(&view)), "no positions recorded yet");
}

#[test]
fn the_demo_plan_has_a_message_for_every_chart() {
    let mut connection = test_connection();
    let demo: serde_json::Value = serde_json::from_str(include_str!("../../../../doc/examples/demo-plan.json")).unwrap();
    tools::run(&mut connection, "import_plan", serde_json::json!({ "plan": demo })).unwrap();
    let plan = store::load(&mut connection, "2027-01-01".parse().unwrap()).unwrap();
    for (input, message) in [
        (json(r#"{"kind":"expenses"}"#), "Housing is the largest block with 691.18 € of 1,598.47 € a month."),
        (
            json(r#"{"kind":"budget"}"#),
            "Of 3,280.00 € a month, 1,598.47 € (49 %) are spent and 700.00 € (21 %) saved; 981.53 € are left.",
        ),
        (
            json(r#"{"kind":"net_worth"}"#),
            "Net worth without the things you own is 31,119.62 €, 15,592.92 € more than in December 2025. The portfolio is worth 24,705.05 €.",
        ),
        (json(r#"{"kind":"forecast"}"#), "With 700 € a month the portfolio reaches 50,000 € in July 2029."),
        (
            json(r#"{"kind":"emergency_fund"}"#),
            "8,050.40 € cover 6.6 months without income, which reaches the target of 6 months.",
        ),
        (
            json(r#"{"kind":"breakdown"}"#),
            "Apple Inc is the largest part with 3,589.94 €, 15 % of 24,705.05 €. \
             The holdings behind 2,373.03 € are not known.",
        ),
        (json(r#"{"kind":"goals"}"#), "1 of 3 milestones reached. Next: 50,000 € portfolio, at 49 %."),
        (json(r#"{"kind":"yearly_costs"}"#), "June is the most expensive month with 99.99 € of 352.65 € a year."),
    ] {
        assert_eq!(chart(&plan, input).unwrap().summary, message);
    }
}

fn json(input: &str) -> ChartInput {
    serde_json::from_str(input).unwrap()
}

#[test]
fn spending_comes_from_the_transactions() {
    let booking = |day: &str, amount: f64| bookings::Booking {
        account_id: 1,
        day: day.parse().unwrap(),
        amount: euros(amount),
        currency: "EUR".to_string(),
        ..Default::default()
    };
    let plan = Plan {
        bookings: vec![
            booking("2026-09-05", -100.0),
            booking("2026-11-05", -350.0),
            booking("2026-11-06", 3000.0),
            booking("2026-12-05", -150.0),
        ],
        ..Default::default()
    };
    assert_eq!(
        summary(spending(&plan, month("2026-12"))),
        "150.00 € a month on average, the most in November 2026 with 350.00 €."
    );
    assert!(problem(spending(&Plan::default(), month("2026-12"))).contains("no transactions"));
}
