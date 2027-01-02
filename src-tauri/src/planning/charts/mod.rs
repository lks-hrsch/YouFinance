//! Charts as images, for the chat. All figures come from the other modules; here they only get a form and a sentence.

use super::{
    bookings,
    breakdown,
    budget,
    goals,
    inputs::*,
    plan::*,
    store::Result,
    types::*,
    views::*,
    wealth,
};

mod canvas;
mod shapes;
mod words;

use canvas::*;
use shapes::*;
use words::*;

#[cfg(test)]
mod tests;

pub struct Chart {
    pub title: String,
    /// The message of the chart in one sentence
    pub summary: String,
    pub png: Vec<u8>,
}

pub fn chart(plan: &Plan, input: ChartInput) -> Result<Chart> {
    let month = input.month.unwrap_or(plan.today.month());
    let drawing = match input.kind {
        ChartKind::Expenses => expenses(&budget::budget(plan, month)),
        ChartKind::Budget => income_used(&budget::budget(plan, month)),
        ChartKind::NetWorth => net_worth(&wealth::wealth(plan, plan.today)),
        ChartKind::Forecast => {
            let input = ForecastInput { monthly_saving: input.monthly_saving, ..ForecastInput::default() };
            forecast(&goals::forecast(plan, input)?)
        }
        ChartKind::Breakdown => {
            let input = BreakdownInput { by: input.by, limit: Some(LARGEST_ROWS), ..BreakdownInput::default() };
            portfolio(&breakdown::breakdown(plan, input)?)
        }
        ChartKind::EmergencyFund => emergency_fund(&wealth::emergency_fund(plan, plan.today)),
        ChartKind::Goals => milestones(&goals::goals(plan).milestones),
        ChartKind::YearlyCosts => yearly_costs(&budget::yearly_costs(plan, month)),
        ChartKind::Spending => spending(plan, month),
    }?;
    Ok(Chart { png: drawing.canvas.png()?, title: drawing.title, summary: drawing.summary })
}

struct Drawing {
    title: String,
    summary: String,
    canvas: Canvas,
}

impl Drawing {
    fn new(title: impl Into<String>, summary: String) -> Self {
        let title = title.into();
        Drawing { canvas: Canvas::new(&title, &summary), title, summary }
    }

    /// Small print below the chart.
    fn note(&mut self, text: &str) {
        self.canvas.y += 14.0;
        self.canvas.paragraph(text, NOTE);
    }
}

// --- budget ------------------------------------------------------------------------------------------------------------

const MOST_AREAS: usize = 10;

fn expenses(view: &BudgetView) -> Result<Drawing> {
    let total = view.totals.expenses;
    let Some(largest) = view.by_area.first().filter(|_| total > Money::ZERO) else {
        return Err(format!("the budget has no expenses in {}", month_name(view.month)));
    };
    let mut drawing = Drawing::new(
        format!("Expenses by area, {}", month_name(view.month)),
        format!(
            "{} is the largest block with {} of {} a month.",
            brief(&capitalized(&largest.label)),
            money(largest.amount),
            money(total)
        ),
    );
    let shown = if view.by_area.len() > MOST_AREAS { MOST_AREAS - 1 } else { MOST_AREAS };
    let (areas, others) = view.by_area.split_at(shown.min(view.by_area.len()));
    let mut rows: Vec<_> = areas.iter().map(|area| (capitalized(&area.label), area.amount, BLUE)).collect();
    if !others.is_empty() {
        rows.push((format!("Other ({} areas)", others.len()), others.iter().map(|area| area.amount).sum(), GREY));
    }
    let longest = rows.iter().map(|(_, amount, _)| amount.cents()).fold(1.0, f64::max);
    let bar = |(name, amount, color): (String, Money, _)| Bar {
        name,
        figure: money(amount),
        share: amount.share_of(total).map(percent).unwrap_or_default(),
        from: 0.0,
        to: amount.cents() / longest,
        color,
    };
    bars(&mut drawing.canvas, &rows.into_iter().map(bar).collect::<Vec<_>>(), false);
    Ok(drawing)
}

/// A waterfall: each row starts where the one above ends. Unlike one divided bar it has room to name every part, and it
/// can show a plan that spends more than there is.
fn income_used(view: &BudgetView) -> Result<Drawing> {
    let BudgetTotals { income, expenses, saving, left, .. } = view.totals;
    if income <= Money::ZERO {
        return Err(format!("the budget has no income in {}", month_name(view.month)));
    }
    let of_income = |amount: Money| amount.share_of(income).map(percent).unwrap_or_default();
    let rest = if left < Money::ZERO {
        format!("{} a month are not covered", money(-left))
    } else {
        format!("{} are left", money(left))
    };
    let mut drawing = Drawing::new(
        format!("Where the income goes, {}", month_name(view.month)),
        format!(
            "Of {} a month, {} ({}) are spent and {} ({}) saved; {rest}.",
            money(income),
            money(expenses),
            of_income(expenses),
            money(saving),
            of_income(saving)
        ),
    );
    let whole = income.max(expenses + saving).cents();
    let mut used = Money::ZERO;
    let mut rows = vec![Bar {
        name: "Income".to_string(),
        figure: money(income),
        share: of_income(income),
        from: 0.0,
        to: income.cents() / whole,
        color: GREY,
    }];
    let costs = view.by_cost_type.iter().map(|part| (part.label.as_str(), part.amount, BLUE));
    for (name, amount, color) in costs.chain([("Saving", saving, AQUA)]) {
        let from = used.cents() / whole;
        used += amount;
        let (name, figure) = (capitalized(name), money(amount));
        rows.push(Bar { name, figure, share: of_income(amount), from, to: used.cents() / whole, color });
    }
    let (name, color) = if left < Money::ZERO { ("Not covered", RED) } else { ("Left", GREY) };
    let (from, to) = (used.min(income).cents() / whole, used.max(income).cents() / whole);
    let share = if left < Money::ZERO { String::new() } else { of_income(left) };
    rows.push(Bar { name: name.to_string(), figure: money(left), share, from, to, color });
    bars(&mut drawing.canvas, &rows, false);
    Ok(drawing)
}

fn yearly_costs(view: &YearlyCostsView) -> Result<Drawing> {
    let Some(peak) = view.calendar.iter().max_by_key(|month| month.total).filter(|month| month.total > Money::ZERO)
    else {
        return Err("no bill with a due date yet that is not paid monthly".to_string());
    };
    let name = |number: i32| Month::default().add(number - 1);
    let mut drawing = Drawing::new(
        "Yearly and quarterly bills by month",
        format!(
            "{} is the most expensive month with {} of {} a year.",
            name(peak.month).first().0.format("%B"),
            money(peak.total),
            money(view.calendar.iter().map(|month| month.total).sum())
        ),
    );
    let months: Vec<_> = (1..=12)
        .map(|number| {
            let total = view.calendar.iter().filter(|month| month.month == number).map(|month| month.total).sum();
            (name(number).first().0.format("%b").to_string(), total)
        })
        .collect();
    columns(&mut drawing.canvas, &months);
    let budgets = if view.budgets.is_empty() { "" } else { " Without yearly budgets, which have no due date." };
    drawing.note(&format!("My share, in whole euros.{budgets}"));
    if !view.due_date_unknown.is_empty() {
        drawing.note(&format!("Missing, because the due date is unknown: {}.", view.due_date_unknown.join(", ")));
    }
    Ok(drawing)
}

/// The twelve months up to this one, as far as there are transactions.
fn spending(plan: &Plan, month: Month) -> Result<Drawing> {
    let paid = bookings::transactions(
        plan,
        TransactionsInput {
            direction: Some(Direction::Out),
            from: Some(month.add(-11).first()),
            to: Some(month.last()),
            group_by: Some(TransactionGroupBy::Month),
            ..Default::default()
        },
    )?;
    let (Some(first), Some(last)) = (paid.groups.first(), paid.groups.last()) else {
        return Err("there are no transactions yet in these months, see import_transactions".to_string());
    };
    let (first, last): (Month, Month) = (first.label.parse()?, last.label.parse()?);
    let months: Vec<(Month, Money)> = (0..12)
        .map(|n| first.add(n))
        .take_while(|month| *month <= last)
        .map(|month| {
            let of_month = paid.groups.iter().filter(|group| group.label == month.to_string());
            (month, of_month.map(|group| group.total.money_out).sum())
        })
        .collect();
    let average = Money::from_cents(paid.total.money_out.cents() / months.len() as f64);
    let (most, amount) = months.iter().copied().max_by_key(|(_, amount)| *amount).unwrap_or_default();
    let mut drawing = Drawing::new(
        "Spending by month",
        format!("{} a month on average, the most in {} with {}.", money(average), month_name(most), money(amount)),
    );
    let labels = months.iter().map(|(month, amount)| (month.first().0.format("%b").to_string(), *amount));
    columns(&mut drawing.canvas, &labels.collect::<Vec<_>>());
    drawing.note(
        "From the transactions, in whole euros. Without transfers between my own accounts, joint accounts, and money that \
         came back.",
    );
    Ok(drawing)
}

// --- wealth ------------------------------------------------------------------------------------------------------------

fn net_worth(view: &WealthView) -> Result<Drawing> {
    let history = &view.history;
    let (Some(first), Some(last)) = (history.first(), history.last()) else {
        return Err("no balances recorded yet".to_string());
    };
    // months in which accounts are missing say nothing about how much was gained
    let compared = history.iter().find(|point| !point.incomplete).unwrap_or(last);
    let change = last.without_assets - compared.without_assets;
    let direction = if change < Money::ZERO { "less" } else { "more" };
    let compared = if compared.month == last.month {
        String::new()
    } else {
        format!(", {} {direction} than in {}", money(Money(change.0.abs())), month_name(compared.month))
    };
    let things = if view.assets == Money::ZERO { "" } else { " without the things you own" };
    let mut drawing = Drawing::new(
        "Net worth over time",
        format!(
            "Net worth{things} is {}{compared}. The portfolio is worth {}.",
            money(last.without_assets),
            money(last.portfolio)
        ),
    );
    let curve = |name: &str, color, amount: fn(&WealthPoint) -> Money| Curve {
        name: name.to_string(),
        color,
        points: history.iter().map(|point| (point.month, amount(point))).collect(),
    };
    let lines =
        [curve("Net worth", BLUE, |point| point.without_assets), curve("Portfolio", ORANGE, |point| point.portfolio)];
    curves(&mut drawing.canvas, &lines, &time_labels(first.month, last.month), &[]);
    if let Some(point) = history.iter().rfind(|point| point.incomplete) {
        drawing.note(&format!("Up to {}, the balances of some accounts are not known.", month_name(point.month)));
    }
    Ok(drawing)
}

/// At most six names, counted back from the last month; over many years the Januaries.
fn time_labels(first: Month, last: Month) -> Vec<(Month, String)> {
    let months = months_between(first, last);
    if let Some(step) = [1, 2, 3, 4, 6].into_iter().find(|step| months / step < 5) {
        let back = (0..=months).step_by(step as usize).map(|back| last.add(-back));
        return back.map(|month| (month, short_month(month))).collect();
    }
    let years: Vec<_> = (0..=months).map(|ahead| first.add(ahead)).filter(|month| month.number() == 1).collect();
    let every = years.len().div_ceil(6);
    years.into_iter().rev().step_by(every).map(|month| (month, month.to_string()[..4].to_string())).collect()
}

fn emergency_fund(view: &EmergencyFundView) -> Result<Drawing> {
    let Some(months) = view.months else {
        return Err("the budget has no essential expenses yet, so there is nothing an emergency fund would have to cover"
            .to_string());
    };
    let of_target = match (view.target_months, view.target_amount) {
        (Some(target), Some(amount)) if view.amount >= amount => {
            format!(", which reaches the target of {} months", number(target))
        }
        (Some(target), Some(amount)) => {
            format!("; {} are missing for the target of {} months", money(amount - view.amount), number(target))
        }
        _ => String::new(),
    };
    let mut drawing = Drawing::new(
        "Emergency fund",
        format!("{} cover {} months without income{of_target}.", money(view.amount), number(months)),
    );
    let canvas = &mut drawing.canvas;
    canvas.y += 62.0;
    let hero = number(months);
    canvas.text(MARGIN, canvas.y, &hero, HERO, Anchor::Start);
    let beside = view.target_months.map_or("months".to_string(), |target| format!("months, target {}", number(target)));
    canvas.text(MARGIN + width(&hero, HERO) + 16.0, canvas.y, &beside, LABEL, Anchor::Start);
    canvas.y += 30.0;
    let end = months.max(view.target_months.unwrap_or(months)).ceil().clamp(1.0, 600.0);
    meter(canvas, months, view.target_months, end as i32);
    drawing.note(&format!("Without income, {} a month would still have to be paid.", money(view.monthly_need)));
    Ok(drawing)
}

// --- goals -------------------------------------------------------------------------------------------------------------

fn milestones(goals: &[GoalView]) -> Result<Drawing> {
    if goals.is_empty() {
        return Err("no milestones entered yet".to_string());
    }
    let reached = goals.iter().filter(|goal| goal.reached).count();
    let next = goals.iter().find(|goal| !goal.reached);
    let next = next.map_or(String::new(), |goal| {
        let progress = goal.progress.map_or(String::new(), |progress| format!(", at {}", percent(progress)));
        format!(" Next: {}{progress}.", brief(&goal.goal.text))
    });
    let mut drawing =
        Drawing::new("Milestones", format!("{reached} of {} milestones reached.{next}", goals.len()));
    let rows: Vec<_> = goals
        .iter()
        .map(|goal| {
            let progress = if goal.reached { 1.0 } else { goal.progress.unwrap_or(0.0) };
            let (figure, share) = match (goal.reached, goal.current) {
                (true, _) => {
                    let when = goal.goal.reached_at.map(|day| " ".to_string() + &short_month(day.month()));
                    (format!("Reached{}", when.unwrap_or_default()), percent(1.0))
                }
                (false, Some(current)) => (figure_of(current, goal.goal.metric), percent(progress)),
                (false, None) => ("Open".to_string(), "–".to_string()),
            };
            Bar { name: goal.goal.text.clone(), figure, share, from: 0.0, to: progress, color: BLUE }
        })
        .collect();
    bars(&mut drawing.canvas, &rows, true);
    Ok(drawing)
}

fn figure_of(value: f64, metric: Option<Metric>) -> String {
    match metric {
        Some(Metric::EmergencyFundMonths) => format!("{} months", number(value)),
        _ => money(Money::from_euros(value)),
    }
}

/// Further ahead a forecast says little, and its last years would flatten everything before.
const LONGEST_FORECAST: i32 = 30;

fn forecast(view: &ForecastView) -> Result<Drawing> {
    let nothing = view.points.iter().all(|point| point.portfolio.max(point.portfolio_as_planned) <= Money::ZERO);
    let Some(start) = view.points.first().filter(|_| !nothing) else {
        return Err("nothing to forecast yet: there are no positions and no savings in the budget".to_string());
    };
    let compared = view.monthly_saving != view.planned_monthly_saving;
    let ahead = |month: Month| months_between(start.month, month);
    let targets: Vec<_> = view
        .targets
        .iter()
        .filter(|target| target.metric == Metric::Portfolio && target.target > start.portfolio)
        .collect();
    let dates = targets.iter().flat_map(|target| [target.reached, target.reached_as_planned]).flatten();
    let years = dates.map(|month| ahead(month) / 12 + 2).filter(|years| *years <= LONGEST_FORECAST).max();
    let years = years.unwrap_or(LONGEST_FORECAST).max(10);
    let points: Vec<_> = view.points.iter().take_while(|point| ahead(point.month) <= years * 12).collect();

    let saving = round_money(view.monthly_saving);
    let message = targets.first().map(|target| {
        let date = |month: Option<Month>| month.map_or("not within 60 years".to_string(), month_name);
        let instead = if compared && target.reached != target.reached_as_planned {
            format!(" instead of {}", date(target.reached_as_planned))
        } else {
            String::new()
        };
        let amount = round_money(target.target);
        match target.reached {
            Some(month) => {
                format!("With {saving} a month the portfolio reaches {amount} in {}{instead}.", month_name(month))
            }
            None => format!("With {saving} a month the portfolio does not reach {amount} within 60 years."),
        }
    });
    let last = points[points.len() - 1];
    let mut drawing = Drawing::new(
        "Portfolio forecast",
        message.unwrap_or_else(|| {
            let (amount, month) = (money(last.portfolio), month_name(last.month));
            format!("With {saving} a month the portfolio grows to {amount} by {month}.")
        }),
    );

    let curve = |name: String, color, amount: fn(&ForecastPoint) -> Money| Curve {
        name,
        color,
        points: points.iter().map(|point| (point.month, amount(point))).collect(),
    };
    let planned = format!("Plan: {} a month", round_money(view.planned_monthly_saving));
    let mut lines = vec![curve(planned, BLUE, |point| point.portfolio_as_planned)];
    if compared {
        lines.push(curve(format!("{saving} a month"), ORANGE, |point| point.portfolio));
    }
    let highest = points.iter().map(|point| point.portfolio.max(point.portfolio_as_planned)).max().unwrap_or_default();
    let every = [1, 2, 5, 10].into_iter().find(|step| years / step < 8).unwrap_or(10);
    let year_ends = points.iter().filter(|point| ahead(point.month) >= 12 && point.month.year() % every == 0);
    let mut labels = vec![(start.month, "Today".to_string())];
    labels.extend(year_ends.map(|point| (point.month, point.month.year().to_string())));
    let targets: Vec<_> = targets
        .iter()
        .filter(|target| target.target <= highest)
        .map(|target| Target { name: target.label.clone(), amount: target.target })
        .collect();
    curves(&mut drawing.canvas, &lines, &labels, &targets);
    drawing.note(&format!(
        "In today's money, assuming a return of {} % a year after inflation. An assumption, not a promise.",
        number(view.real_return * 100.0)
    ));
    Ok(drawing)
}

// --- portfolio ---------------------------------------------------------------------------------------------------------

const LARGEST_ROWS: i32 = 15;

fn portfolio(view: &BreakdownView) -> Result<Drawing> {
    if view.total <= Money::ZERO {
        return Err("no positions recorded yet".to_string());
    }
    let by = match view.by {
        BreakdownBy::Company => "company",
        BreakdownBy::Fund => "position",
        BreakdownBy::Country => "country",
        BreakdownBy::Sector => "sector",
        BreakdownBy::AssetClass => "asset class",
    };
    // "part", because gold or cash can come first, too, whatever the rows are grouped by
    let largest = view.rows.iter().find(|row| !row.unresolved).map_or(String::new(), |row| {
        let (name, amount) = (brief(&capitalized(&row.name)), money(row.amount));
        format!("{name} is the largest part with {amount}, {} of {}.", percent(row.share), money(view.total))
    });
    let unknown = if view.unresolved == Money::ZERO || view.by == BreakdownBy::Fund {
        String::new()
    } else {
        format!("The holdings behind {} are not known.", money(view.unresolved))
    };
    let mut drawing = Drawing::new(format!("Portfolio by {by}"), format!("{largest} {unknown}").trim().to_string());
    let longest = view.rows.iter().map(|row| row.amount.cents()).fold(1.0, f64::max);
    let mut rows: Vec<_> = view
        .rows
        .iter()
        .map(|row| Bar {
            name: capitalized(&row.name),
            figure: money(row.amount),
            share: percent(row.share),
            from: 0.0,
            to: row.amount.cents() / longest,
            color: if row.unresolved { GREY } else { BLUE },
        })
        .collect();
    if view.rest != Money::ZERO {
        // without a bar: next to the sum of a thousand companies, the largest ones would vanish
        let count = f64::from(view.row_count) - view.rows.len() as f64;
        rows.push(Bar {
            name: format!("Other ({})", whole_number(Money::from_euros(count))),
            figure: money(view.rest),
            share: view.rest.share_of(view.total).map(percent).unwrap_or_default(),
            from: 0.0,
            to: 0.0,
            color: GREY,
        });
    }
    bars(&mut drawing.canvas, &rows, false);
    Ok(drawing)
}
