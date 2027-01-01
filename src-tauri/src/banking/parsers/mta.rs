use std::io::Read;

use chrono::NaiveDate;

use crate::model::NewTransaction;

/// A field of a text has at most this many characters. One that is full goes on in the next one.
const FIELD_WIDTH: usize = 27;
/// The same for the lines of a text without fields.
const LINE_WIDTH: usize = 65;

/// Whether money leaves the account, and where the amount starts. After the value date and maybe the booking date follow
/// D (debit) or C (credit), with an R in front if that is taken back, and maybe the third letter of the currency.
fn debit_mark(tag61: &str) -> Option<(bool, usize)> {
    let start = tag61.find(|c: char| !c.is_ascii_digit())?;
    let letters: String = tag61[start..].chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    let (is_reversed, mark) = match letters.strip_prefix('R') {
        Some(rest) => (true, rest),
        None => (false, letters.as_str()),
    };
    let is_debit = match mark.chars().next()? {
        'D' => true,
        'C' => false,
        _ => return None,
    };
    Some((is_debit != is_reversed, start + letters.len()))
}

/// The tags of a file with their values, which keep their line breaks. A line with only a dash ends a statement; it is
/// returned as the tag "-".
fn tags(contents: &str) -> Vec<(&str, String)> {
    let mut tags: Vec<(&str, String)> = Vec::new();
    for line in contents.lines() {
        let tag = line.strip_prefix(':').and_then(|line| line.split_once(':'));
        let tag = tag.filter(|(tag, _)| (2..=3).contains(&tag.len()) && tag.bytes().all(|b| b.is_ascii_alphanumeric()));
        if line.trim_end() == "-" {
            tags.push(("-", String::new()));
        } else if let Some((tag, value)) = tag {
            tags.push((tag, value.to_string()));
        } else if let Some((_, value)) = tags.last_mut() {
            value.push('\n');
            value.push_str(line);
        }
    }
    tags
}

/// Booking day and value date. `:61:` begins with the value date as YYMMDD. The booking day follows as MMDD, in the year
/// that is nearest; without it both are the same.
fn days(tag61: &str) -> (String, Option<String>) {
    let (year, month, day) = (&tag61[..2], &tag61[2..4], &tag61[4..6]);
    let value_date = format!("20{}-{}-{}", year, month, day);
    // interest can have a value date such as 30 February
    let is_real = value_date.parse::<NaiveDate>().is_ok();
    let Some(booked) = tag61.get(6..10).filter(|booked| booked.bytes().all(|b| b.is_ascii_digit())) else {
        return (value_date.clone(), Some(value_date));
    };
    let months = |text: &str| text.parse::<i32>().unwrap_or_default();
    let year = match months(&booked[..2]) - months(month) {
        ..=-7 => months(year) + 1,
        7.. => months(year) - 1,
        _ => months(year),
    };
    (format!("20{:02}-{}-{}", year, &booked[..2], &booked[2..]), Some(value_date).filter(|_| is_real))
}

/// The transaction of a `:61:` line, without any text.
fn transaction(
    tag61: &str,
    account_number: &Option<String>,
    currency: &str,
    bank_account_id: i32,
) -> Result<NewTransaction, String> {
    let is_date = |date: &str| date.bytes().all(|b| b.is_ascii_digit());
    if !tag61.get(..10).is_some_and(str::is_ascii) || !is_date(&tag61[..6]) {
        return Err(format!("MT940: '{}' is not a transaction", tag61));
    }
    let Some((is_debit, amount_start)) = debit_mark(tag61) else {
        return Err(format!("MT940: no amount in '{}'", tag61));
    };
    let amount: String = tag61[amount_start..].chars().take_while(|c| c.is_ascii_digit() || *c == ',').collect();
    let amount = amount.replace(',', ".").parse::<f64>().unwrap_or_default();
    let (booking_date, value_date) = days(tag61);

    Ok(NewTransaction {
        booking_text: String::new(),
        debtor_name: None,
        debtor_iban: account_number.clone(),
        debtor_bic: None,
        creditor_name: None,
        creditor_iban: None,
        creditor_bic: None,
        amount_minor: ((if is_debit { -amount } else { amount }) * 100.0).round() as i32,
        currency_code: currency.to_string(),
        booking_date,
        value_date,
        balance_after_minor: None,
        mandate_reference: None,
        remittance_information: None,
        bank_account_id,
    })
}

/// Lines of a text as one. Only after one that is not full there was a break.
fn joined<'a>(lines: impl IntoIterator<Item = &'a str>, width: usize) -> String {
    let mut text = String::new();
    let mut is_full = true;
    for line in lines {
        if !is_full && !text.ends_with(' ') && !line.starts_with(' ') {
            text.push(' ');
        }
        text.push_str(line);
        is_full = line.chars().count() >= width;
    }
    text.trim().to_string()
}

/// Whether the value of `:86:` has fields: a code of three digits, which may be missing, then ?00, ?20 and so on.
fn has_fields(tag86: &str) -> bool {
    let code = tag86.bytes().take_while(u8::is_ascii_digit).count();
    let field = tag86.as_bytes().get(code..code + 3);
    code <= 3 && field.is_some_and(|field| field[0] == b'?' && field[1..].iter().all(u8::is_ascii_digit))
}

/// Adds what `:86:` says about the transaction before it.
fn add_details(transaction: &mut NewTransaction, tag86: &str) {
    let fields = tag86.replace('\n', "");
    if !has_fields(&fields) {
        transaction.remittance_information = Some(joined(tag86.lines(), LINE_WIDTH)).filter(|text| !text.is_empty());
        return;
    }
    let mut remittance = String::new();
    let mut in_remittance = false;
    // the text of banks that do not mark it with SVWZ+
    let mut unmarked = Vec::new();
    let mut in_reference = false;

    for part in fields.split('?') {
        // a text can go on with any letter, also with one of two bytes
        let (Some(code), Some(part_val)) = (part.get(0..2), part.get(2..)) else { continue };

        if code == "00" {
            transaction.booking_text = part_val.to_string();
        } else if code == "30" {
            transaction.creditor_bic = Some(part_val.to_string());
            in_remittance = false;
        } else if code == "31" {
            transaction.creditor_iban = Some(part_val.to_string());
            in_remittance = false;
        } else if code == "32" || code == "33" {
            transaction.creditor_name.get_or_insert_default().push_str(part_val);
            in_remittance = false;
        } else if code.starts_with('2') || code.starts_with('6') {
            if let Some(idx) = part_val.find("SVWZ+") {
                in_remittance = true;
                if !remittance.is_empty() {
                    remittance.push(' ');
                }
                remittance.push_str(&part_val[idx + 5..]);
            } else if in_remittance {
                remittance.push_str(part_val);
            }

            // EREF+, MREF+ and the like
            let is_reference =
                part_val.as_bytes().get(4) == Some(&b'+') && part_val.bytes().take(4).all(|b| b.is_ascii_uppercase());
            if !is_reference && !in_reference {
                unmarked.push(part_val);
            }
            in_reference = (is_reference || in_reference) && part_val.chars().count() >= FIELD_WIDTH;
        } else {
            in_remittance = false;
        }
    }
    if remittance.is_empty() {
        remittance = joined(unmarked, FIELD_WIDTH);
    }
    transaction.remittance_information = Some(remittance).filter(|text| !text.is_empty());
}

pub fn parse_mta<R: Read>(mut reader: R, bank_account_id: i32) -> Result<Vec<NewTransaction>, String> {
    let mut contents = String::new();
    reader.read_to_string(&mut contents).map_err(|e| e.to_string())?;

    let mut transactions: Vec<NewTransaction> = Vec::new();
    // Where the current statement starts, its account and its currency
    let mut start = 0;
    let mut account_number = None;
    let mut currency = "EUR".to_string();
    let mut last_tag = "";

    for (tag, value) in tags(&contents) {
        match tag {
            "-" | "20" => {
                start = transactions.len();
                account_number = None;
                currency = "EUR".to_string();
            }
            "25" => account_number = Some(value.replace('\n', "")),
            // Opening and closing balance: F of the statement, M if it is split into several pages
            "60F" | "60M" | "62F" | "62M" => {
                if let Some(found) = value.get(7..10) {
                    currency = found.to_string();
                    for transaction in &mut transactions[start..] {
                        transaction.currency_code = currency.clone();
                    }
                }
            }
            "61" => transactions.push(transaction(&value, &account_number, &currency, bank_account_id)?),
            // Behind another tag, it is about the whole statement
            "86" if last_tag == "61" => {
                if let Some(transaction) = transactions.last_mut() {
                    add_details(transaction, &value);
                }
            }
            _ => {}
        }
        last_tag = tag;
    }

    Ok(transactions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use rstest::rstest;

    #[rstest]
    #[case::standard_valid(
        "-
:20:STARTUMS
:25:12345678/1111111111
:28C:0
:60F:C240110EUR1367,23
:61:2401100110DR46,55NDDTKREF+
:86:105?00EINZUGSERMAECHTIGUNG?20EREF+XXXXXXXXXXXX
?21KREF+XXXXXXXXXXXXXXXXXXXX?22MREF+XXXXXXXXXXXX
?30BANKDEFFXXX?31DE00XXXXXXXXXXXXXXX?32Example Payee GmbH
?24SVWZ+Monthly subscription
:62F:C240110EUR1320,68
-",
        1,
        "EINZUGSERMAECHTIGUNG",
        -4655,
        "2024-01-10",
        Some("Example Payee GmbH"),
        Some("BANKDEFFXXX"),
        Some("DE00XXXXXXXXXXXXXXX")
    )]
    #[case::credit_missing_tags(
        "-
:61:2412311231CR1234,56NTRFNONREF
:86:?00LOHN/GEHALT?32My Employer
-",
        2,
        "LOHN/GEHALT",
        123456,
        "2024-12-31",
        Some("My Employer"),
        None,
        None
    )]
    #[case::multi_line_remittance_anonymized(
        "-
:20:STARTUMS
:61:2401100110DR46,55NDDTKREF+
:86:105?00EINZUGSERMAECHTIGUNG?20EREF+Beleg-Nr.123
?23SVWZ+Konsumausgaben + Datea
?24bend + Geschenke (EXT-KONSU?25M) /.DA-2. IBAN: DE00000000
?26000000000000 BIC: EXAMXXX?27XX?30EXAMXXX
?31DE00000000000000000000?32Max Mustermann
-",
        1,
        "EINZUGSERMAECHTIGUNG",
        -4655,
        "2024-01-10",
        Some("Max Mustermann"),
        Some("EXAMXXX"),
        Some("DE00000000000000000000")
    )]
    fn test_parse_mta_parameterized(
        #[case] mta_data: &str,
        #[case] expected_account: i32,
        #[case] expected_booking_text: &str,
        #[case] expected_amount_minor: i32,
        #[case] expected_booking_date: &str,
        #[case] expected_name: Option<&str>,
        #[case] expected_bic: Option<&str>,
        #[case] expected_iban: Option<&str>,
    ) {
        let reader = Cursor::new(mta_data);
        let result = parse_mta(reader, expected_account).unwrap();

        let tx = &result[0]; // Assuming each parameterized case focuses on the first or only tx
        assert_eq!(tx.booking_text, expected_booking_text);
        assert_eq!(tx.amount_minor, expected_amount_minor);
        assert_eq!(tx.booking_date, expected_booking_date);
        assert_eq!(tx.creditor_name.as_deref(), expected_name);
        assert_eq!(tx.creditor_bic.as_deref(), expected_bic);
        assert_eq!(tx.creditor_iban.as_deref(), expected_iban);
        assert_eq!(tx.bank_account_id, expected_account);
    }

    #[rstest]
    #[case::debit("2401100110D46,55NDDTKREF+", -4655)]
    #[case::credit("2401100110C46,55NTRFKREF+", 4655)]
    #[case::without_booking_date("240110D46,NDDTKREF+", -4600)]
    #[case::currency_letter("2401100110CR1234,5NTRFKREF+", 123450)]
    // a debit that is taken back comes in again, and the other way round
    #[case::reversed_debit("2401100110RD46,55NDDTKREF+", 4655)]
    #[case::reversed_credit("2401100110RCR46,55NTRFKREF+", -4655)]
    // the letters of the reference are not a mark
    #[case::reference("2401100110C46,55NDDTDRINK", 4655)]
    fn test_debit_and_credit_marks(#[case] tag61: &str, #[case] expected: i32) {
        let data = format!(":20:X\n:61:{}\n:86:105?00TEXT?üTEXT\n-", tag61);
        assert_eq!(parse_mta(Cursor::new(data), 1).unwrap()[0].amount_minor, expected);
    }

    fn parse(data: &str) -> Vec<NewTransaction> {
        parse_mta(Cursor::new(data), 1).unwrap()
    }

    /// The first date is the value date, the second one the booking day.
    #[rstest]
    #[case::same("2401100110D1,", "2024-01-10", Some("2024-01-10"))]
    #[case::booked_later("2611301202D1,", "2026-12-02", Some("2026-11-30"))]
    #[case::booked_earlier("2612021130D1,", "2026-11-30", Some("2026-12-02"))]
    #[case::booked_in_the_new_year("2612310102D1,", "2027-01-02", Some("2026-12-31"))]
    #[case::value_in_the_new_year("2701011230D1,", "2026-12-30", Some("2027-01-01"))]
    #[case::only_one_date("261130D1,", "2026-11-30", Some("2026-11-30"))]
    // banks calculate interest with 30 days in every month
    #[case::no_real_day("2602300302D1,", "2026-03-02", None)]
    fn test_booking_day_and_value_date(#[case] tag61: &str, #[case] booked: &str, #[case] value: Option<&str>) {
        let found = parse(&format!(":20:X\n:61:{}NMSCNONREF\n:86:105?00TEXT\n-", tag61));
        assert_eq!((found[0].booking_date.as_str(), found[0].value_date.as_deref()), (booked, value));
    }

    #[test]
    fn test_transactions_without_details() {
        let found = parse(
            ":20:X
:25:12345678/1111111111
:60F:C261201EUR2000,00
:61:2612021202D50,00NMSCNONREF
:61:2612031203D60,00NDDTNONREF
:86:105?00LASTSCHRIFT?32Example Payee GmbH
:61:2612041204D70,00NMSCNONREF//4711
SUPPLEMENTARY DETAILS
:62F:C261204EUR1820,00
:86:About the whole statement
-",
        );
        let short = |one: &NewTransaction| (one.amount_minor, one.booking_text.clone(), one.creditor_name.clone());
        assert_eq!(
            found.iter().map(short).collect::<Vec<_>>(),
            [
                (-5000, String::new(), None),
                (-6000, "LASTSCHRIFT".to_string(), Some("Example Payee GmbH".to_string())),
                (-7000, String::new(), None),
            ]
        );
        assert!(found.iter().all(|one| one.remittance_information.is_none() && one.debtor_iban.is_some()));
    }

    #[rstest]
    #[case::first_page(":60F:C261201USD1,00", "", "USD")]
    #[case::next_page(":60M:C261201USD1,00", ":62M:C261201USD1,00", "USD")]
    #[case::only_at_the_end("", ":62F:D261201CHF1,00", "CHF")]
    #[case::not_said("", "", "EUR")]
    #[case::cut_off(":60F:C2612", "", "EUR")]
    fn test_currency(#[case] before: &str, #[case] after: &str, #[case] expected: &str) {
        let found = parse(&format!(":20:X\n{}\n:61:2612021202D1,NMSC\n:86:105?00TEXT\n{}\n-", before, after));
        assert_eq!(found[0].currency_code, expected);
    }

    /// Not every bank writes a dash between two statements.
    #[test]
    fn test_statements_keep_their_own_account_and_currency() {
        let statement = |number: i32, currency: &str| {
            format!(":20:X\n:25:12345678/{}\n:60F:C261201{}1,00\n:61:2612021202D1,NMSC\n", number, currency)
        };
        let found = parse(&[statement(1, "USD"), statement(2, "EUR")].concat());
        let short = |one: &NewTransaction| (one.debtor_iban.clone().unwrap(), one.currency_code.clone());
        let expected = [("12345678/1", "USD"), ("12345678/2", "EUR")];
        assert_eq!(
            found.iter().map(short).collect::<Vec<_>>(),
            expected.map(|(account, currency)| (account.to_string(), currency.to_string()))
        );
    }

    #[rstest]
    #[case::svwz("105?00TEXT?20EREF+1?21SVWZ+Monthly sub?22scription?32Shop", Some("Monthly subscription"))]
    #[case::no_marks("105?00TEXT?20Strom Abschlag?21Vertrag 4711?32Shop", Some("Strom Abschlag Vertrag 4711"))]
    // a field of 27 characters is full and goes on in the next one
    #[case::full_field("105?00TEXT?20Mitgliedsbeitrag fuer Dezem?21ber?32Shop", Some("Mitgliedsbeitrag fuer Dezember"))]
    #[case::after_references("105?00TEXT?20EREF+4711?21MREF+M-1?22Miete?32Shop", Some("Miete"))]
    #[case::long_reference("105?00TEXT?20EREF+1234567890123456789012?213456?22Miete?32Shop", Some("Miete"))]
    #[case::only_references("105?00TEXT?20EREF+4711?21KREF+NONREF?32Shop", None)]
    #[case::more_fields("105?00TEXT?20Miete?32Shop?60Dezember", Some("Miete Dezember"))]
    #[case::no_fields("Miete Dezember\nHausverwaltung", Some("Miete Dezember Hausverwaltung"))]
    #[case::question("Wohin? 12 Uhr", Some("Wohin? 12 Uhr"))]
    #[case::empty("", None)]
    fn test_remittance_information(#[case] tag86: &str, #[case] expected: Option<&str>) {
        let found = parse(&format!(":20:X\n:61:2612021202D1,NMSC\n:86:{}\n-", tag86));
        assert_eq!(found[0].remittance_information.as_deref(), expected);
    }

    #[test]
    fn test_parse_mta_multiple_transactions_per_block() {
        let mta_data = "-
:20:STARTUMS
:25:12345678/1111111111
:28C:0
:60F:C240110EUR1367,23
:61:2401100110DR46,55NDDTKREF+
:86:105?00EINZUGSERMAECHTIGUNG?30BANKDEFFXXX?31DE00XXXXXXXXXXXXXXX?32Example Payee GmbH
:61:2401100110CR10,00NTRFKREF+
:86:166?00GUTSCHRIFT?32A Friend
:62F:C240110EUR1330,68
-";
        let reader = Cursor::new(mta_data);
        let result = parse_mta(reader, 1).unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].amount_minor, -4655);
        assert_eq!(result[0].creditor_name.as_deref(), Some("Example Payee GmbH"));
        assert_eq!(result[1].amount_minor, 1000);
        assert_eq!(result[1].creditor_name.as_deref(), Some("A Friend"));
    }
}
