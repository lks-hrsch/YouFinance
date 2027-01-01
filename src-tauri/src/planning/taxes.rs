//! Saver's allowance.

use super::{
    plan::*,
    types::*,
    views::*,
};

/// Default year: the current one, or the latest one with entries if the current one has none.
pub fn taxes(plan: &Plan, year: Option<i32>) -> TaxesView {
    let mut years: Vec<i32> = plan.tax_allowances.iter().map(|allowance| allowance.year).collect();
    years.sort_unstable_by(|a, b| b.cmp(a));
    years.dedup();

    let current = plan.today.month().year();
    let year = year.or_else(|| years.iter().copied().find(|year| *year == current)).or(years.first().copied());
    let year = year.unwrap_or(current);

    let lines: Vec<TaxAllowanceLine> = plan
        .tax_allowances
        .iter()
        .filter(|allowance| allowance.year == year)
        .map(|allowance| TaxAllowanceLine {
            id: allowance.id,
            allowance: allowance.data.clone(),
            left: rest(allowance.granted.unwrap_or_default(), allowance.used.unwrap_or_default()),
        })
        .collect();
    let limit = plan.settings.tax_allowance_limit;
    let granted = lines.iter().filter_map(|line| line.allowance.granted).sum();
    let used = lines.iter().filter_map(|line| line.allowance.used).sum();
    TaxesView { year, years, limit, granted, used, left: rest(limit, used), lines }
}

fn rest(available: Money, used: Money) -> Money {
    (available - used).max(Money::ZERO)
}

#[cfg(test)]
mod tests {
    use super::{
        super::model::{
            Row,
            TaxAllowance,
        },
        *,
    };

    fn plan(today: &str, entries: &[(i32, Option<i64>, Option<i64>)]) -> Plan {
        let tax_allowances = entries.iter().zip(1..).map(|((year, granted, used), id)| Row {
            id,
            data: TaxAllowance {
                year: *year,
                institution: format!("Bank {id}"),
                granted: granted.map(Money),
                used: used.map(Money),
                ..Default::default()
            },
        });
        Plan { today: today.parse().unwrap(), tax_allowances: tax_allowances.collect(), ..Default::default() }
    }

    #[test]
    fn income_at_a_bank_without_an_allowance_uses_up_the_yearly_limit() {
        let plan =
            plan("2026-06-01", &[(2026, Some(70_000), Some(80_000)), (2026, None, Some(1_820)), (2025, None, None)]);
        let view = taxes(&plan, None);
        assert_eq!((view.year, view.years), (2026, vec![2026, 2025]));
        assert_eq!((view.granted, view.used, view.left), (Money(70_000), Money(81_820), Money(18_180)));
        assert_eq!(view.lines.iter().map(|line| line.left).collect::<Vec<_>>(), [Money::ZERO, Money::ZERO]);
    }

    #[test]
    fn nothing_is_left_once_the_limit_is_exceeded() {
        let view = taxes(&plan("2026-06-01", &[(2026, Some(100_000), Some(100_001))]), None);
        assert_eq!(view.left, Money::ZERO);
    }

    #[test]
    fn the_year_falls_back_to_the_latest_one_with_entries() {
        let entries = [(2024, None, None), (2025, Some(100), None)];
        assert_eq!(taxes(&plan("2026-01-01", &entries), None).year, 2025);
        assert_eq!(taxes(&plan("2024-01-01", &entries), None).year, 2024);

        let asked = taxes(&plan("2026-01-01", &entries), Some(2023));
        assert_eq!((asked.year, asked.lines.len(), asked.left), (2023, 0, Money(100_000)));
        assert_eq!(taxes(&plan("2026-01-01", &[]), None).year, 2026);
    }
}
