//! Weights from market values. Published weights are often rounded to two decimals, which moves cents between companies
//! and leaves the smallest ones with nothing.

use super::labels;
use crate::planning::model::Holding;

/// How far a published weight may be off besides its rounding
const TOLERANCE: f64 = 0.0002;

/// The weights of a complete list with market values in one currency, or why the values cannot be right. `None` if there
/// is nothing to calculate with. `rounding` is the largest rounding error of the published weights.
pub fn exact_weights(holdings: &[Holding], values: &[&str], rounding: f64) -> Option<Result<Vec<f64>, String>> {
    let published: f64 = holdings.iter().map(|holding| holding.weight).sum();
    // rounding errors mostly cancel out. A list of the largest holdings must not be stretched to the whole fund
    if (published - 1.0).abs() > 0.002 + rounding * (holdings.len() as f64).sqrt() {
        return None;
    }
    let values: Vec<f64> = amounts(values)?
        .into_iter()
        .zip(holdings)
        .map(|(value, holding)| value.or((holding.weight == 0.0).then_some(0.0)))
        .collect::<Option<_>>()?;
    let limit = rounding + TOLERANCE;

    // futures may be listed with what they stand for instead of what they are worth, so only the others say how large
    // the fund is
    let others = || holdings.iter().zip(&values).filter(|(holding, _)| !is_cash_or_derivative(holding));
    let fund_value = others().map(|(_, value)| value).sum::<f64>() / others().map(|(holding, _)| holding.weight).sum::<f64>();
    if !(fund_value.is_finite() && fund_value > 0.0) {
        return None;
    }
    let usable: Vec<bool> = holdings
        .iter()
        .zip(&values)
        .map(|(holding, value)| !is_cash_or_derivative(holding) || (value / fund_value - holding.weight).abs() <= limit)
        .collect();
    let (mut sum, mut left) = (0.0, 1.0);
    for ((holding, value), usable) in holdings.iter().zip(&values).zip(&usable) {
        if *usable {
            sum += value;
        } else {
            left -= holding.weight;
        }
    }

    let mut weights = Vec::with_capacity(holdings.len());
    for ((holding, value), usable) in holdings.iter().zip(&values).zip(usable) {
        let weight = if usable { value / sum * left } else { holding.weight };
        if (weight - holding.weight).abs() > limit {
            return Some(Err(format!(
                "The market values do not fit the published weights, e.g. {}: {:.2} % instead of {:.2} %. The published \
                 weights are used.",
                holding.name,
                weight * 100.0,
                holding.weight * 100.0
            )));
        }
        weights.push(weight);
    }
    Some(Ok(weights))
}

fn is_cash_or_derivative(holding: &Holding) -> bool {
    holding.sector.as_deref() == Some(labels::CASH_AND_DERIVATIVES)
        || matches!(holding.asset_class.as_deref(), Some("Cash" | "Money market" | "Derivatives"))
}

/// Amounts like "USD 1.234.567", "$1,234.50" or "1234.5", `None` for a blank one. Nothing at all if they are of several
/// currencies or no amounts.
fn amounts(cells: &[&str]) -> Option<Vec<Option<f64>>> {
    let currency = |cell: &str| -> String {
        cell.chars().filter(|character| character.is_alphabetic() || "$€£¥".contains(*character)).collect()
    };
    let mut filled = cells.iter().filter(|cell| !super::is_blank(cell));
    let first = currency(filled.next()?);
    if filled.any(|cell| currency(cell) != first) {
        return None;
    }

    // "1.234" alone may mean both, but some amount in the column tells which sign is the decimal one
    let decimal_sign = cells.iter().find_map(|cell| {
        let (before, decimals) = cell.rsplit_once([',', '.'])?;
        let sign = cell[before.len()..].chars().next()?;
        let other = if sign == ',' { '.' } else { ',' };
        let digits = decimals.chars().filter(char::is_ascii_digit).count();
        (!before.contains(sign) && (digits != 3 || before.contains(other))).then_some(sign)
    });
    let amount = |cell: &str| -> Option<f64> {
        let plain: String = cell
            .chars()
            .filter_map(|character| match character {
                '0'..='9' => Some(character),
                '-' | '−' => Some('-'),
                _ if Some(character) == decimal_sign => Some('.'),
                _ => None,
            })
            .collect();
        plain.parse().ok()
    };
    cells.iter().map(|cell| if super::is_blank(cell) { Some(None) } else { amount(cell).map(Some) }).collect()
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case(&["USD 1.234.567", "USD 4.198", "USD 0"], &[1_234_567.0, 4_198.0, 0.0])]
    #[case(&["$1,234,567.50", "$4,198.00", "-$3.25"], &[1_234_567.5, 4_198.0, -3.25])]
    #[case(&["4.198", "1.234,5 "], &[4_198.0, 1_234.5])]
    #[case(&["4198.125", "1234.5", "7"], &[4_198.125, 1_234.5, 7.0])]
    #[case(&["1,234.567", "4,198"], &[1_234.567, 4_198.0])]
    #[case(&["1 234 EUR", "5'678 EUR", "EUR -9"], &[1_234.0, 5_678.0, -9.0])]
    fn reads_amounts(#[case] cells: &[&str], #[case] expected: &[f64]) {
        assert_eq!(amounts(cells).unwrap(), expected.iter().copied().map(Some).collect::<Vec<_>>());
    }

    #[test]
    fn amounts_of_several_currencies_are_useless() {
        assert_eq!(amounts(&["USD 5", "EUR 5"]), None);
        assert_eq!(amounts(&["n/a", "n/a"]), None);
        assert_eq!(amounts(&["", "-"]), None);
        assert_eq!(amounts(&["USD 5", "-", ""]), Some(vec![Some(5.0), None, None]));
    }
}
