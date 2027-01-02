//! Figures in words, as they appear in charts and summaries.

use crate::planning::types::*;

/// 1,234.56 €
pub fn money(amount: Money) -> String {
    let text = amount.to_string();
    let (euros, cents) = text.split_once('.').unwrap_or((&text, "00"));
    format!("{}.{cents} €", grouped(euros))
}

/// A round amount without cents, as people write targets: 50,000 €
pub fn round_money(amount: Money) -> String {
    money(amount).replace(".00 €", " €")
}

/// 1,235: for labels that have no room for cents
pub fn whole_number(amount: Money) -> String {
    grouped(&((amount.cents() / 100.0).round() as i64).to_string())
}

/// 12.5k on an axis that goes beyond 10,000, otherwise 1,250
pub fn short_number(amount: Money, highest: f64) -> String {
    let (unit, name) = match highest / 100.0 {
        highest if highest >= 1e6 => (1e6, "M"),
        highest if highest >= 1e4 => (1e3, "k"),
        _ => return whole_number(amount),
    };
    let number = (amount.cents() / 100.0 / unit * 100.0).round() / 100.0;
    if number == 0.0 {
        "0".to_string()
    } else {
        format!("{number}{name}")
    }
}

fn grouped(digits: &str) -> String {
    let (sign, digits) = digits.strip_prefix('-').map_or(("", digits), |digits| ("-", digits));
    let mut text = sign.to_string();
    for (index, digit) in digits.char_indices() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// 43 %, and 4.3 % where a whole number would say too little
pub fn percent(share: f64) -> String {
    match share * 100.0 {
        percent if percent > 0.0 && percent < 0.1 => "< 0.1 %".to_string(),
        percent if percent != 0.0 && percent.abs() < 9.95 => format!("{percent:.1} %"),
        percent => format!("{} %", percent.round()),
    }
}

/// 6, or 5.5
pub fn number(value: f64) -> String {
    format!("{}", (value * 10.0).round() / 10.0)
}

/// January 2027
pub fn month_name(month: Month) -> String {
    month.first().0.format("%B %Y").to_string()
}

/// Jan 2027
pub fn short_month(month: Month) -> String {
    month.first().0.format("%b %Y").to_string()
}

pub fn months_between(from: Month, to: Month) -> i32 {
    (to.year() - from.year()) * 12 + to.number() - from.number()
}

/// A name within a sentence, where it must not take over.
pub fn brief(name: &str) -> String {
    const LONGEST: usize = 48;
    if name.chars().count() <= LONGEST {
        return name.to_string();
    }
    name.chars().take(LONGEST).collect::<String>().trim_end().to_string() + "…"
}

/// housing -> Housing
pub fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_are_grouped() {
        assert_eq!(money(Money(123_456)), "1,234.56 €");
        assert_eq!(money(Money(-123_456_789)), "-1,234,567.89 €");
        assert_eq!(money(Money(-5)), "-0.05 €");
        assert_eq!(money(Money(99_900)), "999.00 €");
        assert_eq!(round_money(Money(5_000_000)), "50,000 €");
        assert_eq!(round_money(Money(5_000_050)), "50,000.50 €");
        assert_eq!(whole_number(Money(-123_456)), "-1,235");
    }

    #[test]
    fn an_axis_uses_one_unit_throughout() {
        assert_eq!(short_number(Money(125_000), 500_000.0), "1,250");
        assert_eq!(short_number(Money(250_000), 1_500_000.0), "2.5k");
        assert_eq!(short_number(Money(0), 1_500_000.0), "0");
        assert_eq!(short_number(Money(125_000_000), 250_000_000.0), "1.25M");
    }

    #[test]
    fn small_shares_keep_a_decimal() {
        assert_eq!(percent(0.4324), "43 %");
        assert_eq!(percent(0.125), "13 %");
        assert_eq!(percent(0.0432), "4.3 %");
        assert_eq!(percent(0.0999), "10 %");
        assert_eq!(percent(0.0004), "< 0.1 %");
        assert_eq!(percent(0.0), "0 %");
        assert_eq!(percent(1.0), "100 %");
    }

    #[test]
    fn names_may_start_with_any_letter() {
        assert_eq!(capitalized("übriges"), "Übriges");
        assert_eq!(capitalized(""), "");
    }
}
