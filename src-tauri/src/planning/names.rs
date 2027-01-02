//! Names of payees. Banks write the same one in many ways: in capitals, with a branch, a city or a receipt number behind
//! it, or with the payment service in front.

/// Lower case words without accents and punctuation; "ä" is "ae". Single letters in a row are one word, so that "H&M",
/// "e.V." and "S.A." stay together.
pub fn words(text: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut letters = String::new();
    let mut end = |word: &mut String, letters: &mut String, next: bool| {
        if word.chars().count() == 1 {
            letters.push_str(word);
            word.clear();
        }
        if !letters.is_empty() && (next || !word.is_empty()) {
            words.push(std::mem::take(letters));
        }
        if !word.is_empty() {
            words.push(std::mem::take(word));
        }
    };
    for character in text.chars() {
        match character {
            'ä' | 'Ä' | 'æ' | 'Æ' => word.push_str("ae"),
            'ö' | 'Ö' => word.push_str("oe"),
            'ü' | 'Ü' => word.push_str("ue"),
            'ß' | 'ẞ' => word.push_str("ss"),
            // the dots of an umlaut as a character of their own, as macOS writes them
            '\u{308}' if word.ends_with(['a', 'o', 'u']) => word.push('e'),
            '\u{300}'..='\u{36f}' | '\'' | '’' | '`' | '´' => {}
            'à'..='å' | 'À'..='Å' => word.push('a'),
            'è'..='ë' | 'È'..='Ë' => word.push('e'),
            'ì'..='ï' | 'Ì'..='Ï' => word.push('i'),
            'ò'..='õ' | 'ø' | 'Ò'..='Õ' | 'Ø' => word.push('o'),
            'ù'..='û' | 'Ù'..='Û' => word.push('u'),
            'ç' | 'Ç' => word.push('c'),
            'ñ' | 'Ñ' => word.push('n'),
            _ if character.is_alphanumeric() => word.extend(character.to_lowercase()),
            _ => end(&mut word, &mut letters, false),
        }
    }
    end(&mut word, &mut letters, true);
    words
}

/// Words between single spaces, so that " word " finds whole words only.
pub fn searchable(text: &str) -> String {
    format!(" {} ", words(text).join(" "))
}

pub fn contains_words<'a>(searchable: &str, mut words: impl Iterator<Item = &'a String>) -> bool {
    words.all(|word| searchable.contains(&format!(" {word} ")))
}

// --- payees ------------------------------------------------------------------------------------------------------------

const LEGAL_FORMS: [&str; 34] = [
    "ab",
    "ag",
    "aps",
    "as",
    "bv",
    "cie",
    "co",
    "cokg",
    "corp",
    "eg",
    "ek",
    "ev",
    "gbr",
    "gmbh",
    "haftungsbeschraenkt",
    "inc",
    "kg",
    "kgaa",
    "limited",
    "llc",
    "ltd",
    "mbh",
    "nv",
    "ohg",
    "oy",
    "plc",
    "sa",
    "sarl",
    "sas",
    "sca",
    "se",
    "spa",
    "srl",
    "ug",
];

/// Courtesies and addresses that some banks add to the name.
const FILLERS: [&str; 7] = ["com", "danke", "dankt", "de", "filiale", "sagt", "www"];

/// They pay for somebody else. Their own name says nothing about who got the money.
const PAYMENT_SERVICES: [&str; 22] = [
    "adyen",
    "afterpay",
    "amazon pay",
    "amazon payments",
    "amznpay",
    "concardis",
    "first data",
    "giropay",
    "izettle",
    "klarna",
    "mollie",
    "nexi",
    "paydirekt",
    "payone",
    "paypal",
    "ratepay",
    "riverty",
    "stripe",
    "sumup",
    "unzer",
    "worldpay",
    "zettle",
];

/// What stands before the merchant in the text of a payment service.
const MERCHANT_AFTER: [&str; 6] =
    ["einkauf bei ", "kauf bei ", "bestellung bei ", "zahlung an ", "purchase at ", "payment to "];

/// References that follow without a separator.
const REFERENCES: [&str; 8] = ["eref", "mref", "cred", "abwa", "abwe", "iban", "bic", "kref"];

/// The words of a name that stay the same from booking to booking: no legal form, no numbers, no courtesies. If nothing
/// is left, all words.
pub fn payee_words(name: &str) -> Vec<String> {
    // card payments: name//city/country
    let name = name.split_once("//").map(|(name, _)| name).filter(|name| !name.trim().is_empty()).unwrap_or(name);
    let all = words(name);
    let stays = |word: &String| {
        let digits = word.chars().filter(char::is_ascii_digit).count();
        let number = word.starts_with(|first: char| first.is_ascii_digit()) || digits >= 3;
        let letter = word.chars().count() == 1;
        !number && !letter && !LEGAL_FORMS.contains(&word.as_str()) && !FILLERS.contains(&word.as_str())
    };
    let kept: Vec<String> = all.iter().filter(|word| stays(word)).cloned().collect();
    if kept.is_empty() {
        all
    } else {
        kept
    }
}

/// Name of a payment service such as PayPal, not of a shop.
pub fn is_payment_service(name: &str) -> bool {
    let name = searchable(name);
    PAYMENT_SERVICES.iter().any(|service| name.starts_with(&format!(" {service} ")))
}

/// The shop behind a payment service, if the name or the text says so: "PAYPAL *SPOTIFY", "Ihr Einkauf bei Spotify AB".
pub fn merchant(name: &str, text: &str) -> Option<String> {
    let has_letters = |name: &str| name.chars().any(char::is_alphabetic);
    if let Some((_, shop)) = name.split_once('*').filter(|(service, _)| is_payment_service(service)) {
        return Some(shop.trim().to_string()).filter(|shop| has_letters(shop));
    }
    let lower = text.to_lowercase();
    // other letters can change their length in lower case, then the positions would not fit
    let found =
        MERCHANT_AFTER.iter().filter_map(|before| lower.find(before).map(|start| start + before.len())).min()?;
    let rest = if lower.len() == text.len() { text.get(found..)? } else { lower.get(found..)? };
    let rest = rest.split([',', ';', '/']).next()?;
    let shop: Vec<&str> = rest
        .split_whitespace()
        .take_while(|word| {
            let plain = words(word).concat();
            !REFERENCES.iter().any(|reference| plain.starts_with(reference) && word.contains([':', '+']))
                && word.chars().filter(char::is_ascii_digit).count() < 3
        })
        .take(5)
        .collect();
    Some(shop.join(" ").trim_end_matches('.').to_string()).filter(|shop| has_letters(shop))
}

// --- IBANs -------------------------------------------------------------------------------------------------------------

/// Upper case without spaces. `None` for what is not an IBAN, such as the "bank code/account number" in MT940 files.
pub fn iban(text: &str) -> Option<String> {
    let iban = text.split_whitespace().collect::<String>().to_uppercase();
    let bytes = iban.as_bytes();
    let is_one = (15..=34).contains(&bytes.len())
        && bytes[..2].iter().all(u8::is_ascii_uppercase)
        && bytes[2..4].iter().all(u8::is_ascii_digit)
        && bytes.iter().all(u8::is_ascii_alphanumeric);
    is_one.then_some(iban)
}

/// Also checks the check digits, for an IBAN that somebody typed.
pub fn checked_iban(text: &str) -> Option<String> {
    iban(text).filter(|iban| check_digits_fit(iban))
}

fn check_digits_fit(iban: &str) -> bool {
    let (start, rest) = iban.split_at(4);
    rest.chars()
        .chain(start.chars())
        .filter_map(|character| character.to_digit(36))
        .fold(0, |sum, value| (sum * if value > 9 { 100 } else { 10 } + value) % 97)
        == 1
}

/// The text with every IBAN shortened to its last four digits, also if it is written in groups of four.
pub fn without_ibans(text: &str) -> String {
    let parts: Vec<&str> = text.split(' ').collect();
    let mut result: Vec<String> = Vec::new();
    let mut index = 0;
    while index < parts.len() {
        // "IBAN:DE02…" and "IBAN+DE02…" are one part
        let start = parts[index].rfind([':', '+', '/', '(']).map_or(0, |separator| separator + 1);
        let longest = if start == parts[index].len() { 0 } else { 9.min(parts.len() - index) };
        let found = (1..=longest).rev().find_map(|count| {
            let joined = [&parts[index][start..], &parts[index + 1..index + count].concat()].concat();
            let candidate = joined.trim_end_matches([',', '.', ';', ')']);
            checked_iban(candidate).map(|iban| (count, iban, joined[candidate.len()..].to_string()))
        });
        match found {
            Some((count, iban, rest)) => {
                result.push(format!("{}…{}{rest}", &parts[index][..start], &iban[iban.len() - 4..]));
                index += count;
            }
            None => {
                result.push(parts[index].to_string());
                index += 1;
            }
        }
    }
    result.join(" ")
}

// --- what the user enters ----------------------------------------------------------------------------------------------

/// How the payee of a budget item recognises its bookings.
#[derive(Clone, Debug, PartialEq)]
pub enum PayeeRule {
    Iban(String),
    /// All of them have to occur in the counterparty or the text
    Words(Vec<String>),
}

/// The alternatives of a payee, which are separated by semicolons. "KD4711 Stadtwerke Nord" has the form of an IBAN too,
/// so the check digits decide.
pub fn payee_rules(payee: &str) -> Vec<PayeeRule> {
    let rules = payee.split(';').map(|part| match checked_iban(part) {
        Some(iban) => PayeeRule::Iban(iban),
        None => PayeeRule::Words(words(part)),
    });
    rules.filter(|rule| *rule != PayeeRule::Words(Vec::new())).collect()
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case("Müller & Söhne", "mueller soehne")]
    #[case("MUELLER & SOEHNE", "mueller soehne")]
    #[case("Mu\u{308}ller", "mueller")]
    #[case("Café-Crème, Straße 5", "cafe creme strasse 5")]
    #[case("H&M", "hm")]
    #[case("Tierfreunde e.V. Nord", "tierfreunde ev nord")]
    #[case("Musik S.à r.l.", "musik sarl")]
    #[case("Ben's Kiosk", "bens kiosk")]
    #[case("  ***  ", "")]
    fn words_ignore_case_accents_and_punctuation(#[case] text: &str, #[case] expected: &str) {
        assert_eq!(words(text).join(" "), expected);
    }

    #[rstest]
    #[case("FRISCHMARKT SAGT DANKE. 46220412//Musterstadt/DE", "frischmarkt")]
    #[case("Frischmarkt GmbH & Co. KG", "frischmarkt")]
    #[case("Frischmarkt 1234", "frischmarkt")]
    #[case("Tonwelle AB P2F3A4B5C6", "tonwelle")]
    #[case("Stadtwerke Musterstadt GmbH", "stadtwerke musterstadt")]
    #[case("o2", "o2")]
    #[case("Fitness24 SE", "fitness24")]
    #[case("www.wolkenspeicher.de", "wolkenspeicher")]
    // nothing but what is left out: then it is the name
    #[case("4711", "4711")]
    #[case("SE Co", "se co")]
    #[case("//MUSTERSTADT", "musterstadt")]
    fn names_are_reduced_to_what_stays_the_same(#[case] name: &str, #[case] expected: &str) {
        assert_eq!(payee_words(name).join(" "), expected);
    }

    #[rstest]
    #[case("PAYPAL *TONWELLE", "", Some("TONWELLE"))]
    #[case("SumUp  *Cafe Blau", "", Some("Cafe Blau"))]
    #[case(
        "PayPal Europe S.a.r.l. et Cie S.C.A",
        "1034/PP.77.PP/. Tonwelle AB, Ihr Einkauf bei Tonwelle AB",
        Some("Tonwelle AB")
    )]
    #[case("Klarna Bank AB", "Dein Einkauf bei Möbel Nord EREF: 889 MREF: 1", Some("Möbel Nord"))]
    #[case("Amazon Payments", "Your purchase at Buchladen Ost 302-118", Some("Buchladen Ost"))]
    #[case("PayPal Europe", "PP.77.PP/. Abbuchung", None)]
    #[case("PAYPAL *4029357733", "", None)]
    // a star alone does not make a payment service
    #[case("TONWELLE *PREMIUM", "", None)]
    fn the_shop_behind_a_payment_service(#[case] name: &str, #[case] text: &str, #[case] expected: Option<&str>) {
        assert_eq!(merchant(name, text).as_deref(), expected);
    }

    #[test]
    fn payment_services_are_known_by_the_start_of_their_name() {
        assert!(is_payment_service("PayPal (Europe) S.à r.l."));
        assert!(is_payment_service("KLARNA BANK AB (PUBL)"));
        assert!(!is_payment_service("Amazon EU S.a r.l."));
        assert!(!is_payment_service("Payment Service GmbH"));
        assert!(!is_payment_service("Stripes and Dots"));
    }

    #[test]
    fn ibans_are_recognised_and_checked() {
        assert_eq!(iban(" de09 0000 0000 0000 0000 01 ").as_deref(), Some("DE09000000000000000001"));
        assert_eq!(iban("12345678/1111111111"), None);
        assert_eq!(iban("Dein Einkauf bei uns"), None);
        assert!(checked_iban("DE09000000000000000001").is_some());
        assert_eq!(checked_iban("DE10000000000000000001"), None);
    }

    #[rstest]
    #[case("IBAN: DE09000000000000000001 BIC: TESTDEFF", "IBAN: …0001 BIC: TESTDEFF")]
    #[case("an DE09 0000 0000 0000 0000 01, danke", "an …0001, danke")]
    #[case("IBAN+DE09000000000000000001", "IBAN+…0001")]
    #[case("Rechnung 4711  vom 1.2.", "Rechnung 4711  vom 1.2.")]
    fn ibans_in_texts_are_shortened(#[case] text: &str, #[case] expected: &str) {
        assert_eq!(without_ibans(text), expected);
    }

    #[test]
    fn a_payee_can_have_alternatives() {
        let word = |words: &[&str]| PayeeRule::Words(words.iter().map(|word| word.to_string()).collect());
        assert_eq!(
            payee_rules("Strom Nord; DE09 0000 0000 0000 0000 01 ;;Stadtwerke"),
            [word(&["strom", "nord"]), PayeeRule::Iban("DE09000000000000000001".to_string()), word(&["stadtwerke"])]
        );
        // a customer number in front of a name is no IBAN, and neither is one with a typing error
        assert_eq!(payee_rules("KD4711 Stadtwerke Nord"), [word(&["kd4711", "stadtwerke", "nord"])]);
        assert_eq!(payee_rules("DE10000000000000000001"), [word(&["de10000000000000000001"])]);
        assert!(payee_rules(" ; - ").is_empty());
        let text = searchable("Abschlag STROM Stadtwerke Nord");
        assert!(contains_words(&text, words("Strom Nord").iter()));
        assert!(!contains_words(&text, words("Strom Werke").iter()));
    }
}
