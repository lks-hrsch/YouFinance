pub fn normalize_date(date_str: &str) -> String {
    // Expected format: DD.MM.YYYY
    let parts: Vec<&str> = date_str.split('.').collect();
    if parts.len() == 3 {
        let day = parts[0];
        let month = parts[1];
        let year = parts[2];
        if day.len() <= 2 && month.len() <= 2 && year.len() == 4 {
            return format!("{}-{:0>2}-{:0>2}", year, month, day);
        }
    }
    date_str.to_string()
}

pub fn none_if_empty(s: Option<String>) -> Option<String> {
    s.filter(|v| !v.trim().is_empty())
}

/// Uppercase and without spaces. `None` for anything else than an IBAN, such as the
/// `bank code/account number` in MTA files.
pub fn normalize_iban(iban: Option<&str>) -> Option<String> {
    let iban: String = iban?.split_whitespace().collect::<String>().to_uppercase();
    let has_country = iban.len() > 2 && iban.chars().take(2).all(|letter| letter.is_ascii_alphabetic());
    has_country.then_some(iban)
}
