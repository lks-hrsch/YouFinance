//! Names of companies, which every issuer writes in its own way.

use std::{
    collections::HashSet,
    sync::LazyLock,
};

/// What is left of a name to compare.
#[derive(Debug, Default, PartialEq)]
pub struct Name {
    /// Without legal form, share class and par value
    pub strict: String,
    /// Also without "Holding", "Group", "& Co", plural, umlauts and spaces
    pub loose: String,
    /// With the legal form, to compare it with a name that was cut off
    pub full: String,
    /// The name says which class of shares it is
    pub share_class: bool,
    /// Depositary receipt: shares traded under an ISIN of another country
    pub receipt: bool,
    /// The issuer may have cut off the end: the name is long, and nothing follows that only stands at the end of a name
    pub cut_off: bool,
}

type Words = LazyLock<HashSet<&'static str>>;

fn words(list: &'static str) -> HashSet<&'static str> {
    list.split_whitespace().collect()
}

static LEGAL_FORMS: Words = LazyLock::new(|| {
    words(
        "INC INCORPORATED CORP CORPORATION COR CO COS COMPANY COMPANIES LTD LIMITED LLC LP PLC SE AG KGAA KG GMBH PBC NV \
         BV SA SAB SAS SPA SCA ASA AS AB OYJ ABP PJSC BHD TBK PT PCL PUBL KK AKTIENGESELLSCHAFT AKTIEBOLAG N REG REGS \
         REGISTERED BEARER UNITS STAPLED ORD ORDINARY COMMON STOCK REIT THE",
    )
});
static SHARE_CLASSES: Words = LazyLock::new(|| {
    words("PREF PREFERRED PREFERENCE PFD PRF VZ VORZUG VORZUGSAKTIEN PAR PS PARTIZIPSCH NON VOTING VOT SUBORDINATE SUB")
});
static RECEIPTS: Words = LazyLock::new(|| words("ADR ADS GDR DEPOSITARY RECEIPT RECEIPTS REPRESENTING SPONSORED UNSPONSORED"));
static CURRENCIES: Words = LazyLock::new(|| {
    words(
        "USD EUR GBP GBX CHF JPY AUD CAD NZD SEK NOK DKK HKD SGD CNY TWD KRW INR IDR THB MYR PHP VND BRL MXN CLP COP ZAR \
         TRY PLN CZK HUF ILS AED SAR QAR KWD EGP",
    )
});
/// Short forms and brands that are written in capitals. Words without a vowel need no mention.
static CAPITALS: Words = LazyLock::new(|| {
    words(
        "AG SE NV SA AB AS ASA BV SAP ASML UBS ABB AIG AXA ING IBM KLA AIA AMD EQT EOG BAE ANZ BASF RWE NVIDIA USA UK US \
         II III ETF ADR GDR REIT",
    )
});

impl Name {
    pub fn of(name: &str) -> Self {
        let plain = fold(&without_par_value(name).join(" ")).replace("PUBLIC LIMITED", "PLC");
        let mut result = Name::default();

        let mut words: Vec<&str> = Vec::new();
        let mut rest = plain.split(' ').peekable();
        while let Some(word) = rest.next() {
            let first = words.is_empty();
            let letter = rest.peek().is_none_or(|next| next.len() <= 2);
            if !first && matches!(word, "CLASS" | "CLAS" | "CLA" | "CL" | "SERIES" | "SER") && letter {
                result.share_class = true;
                rest.next();
            } else if !first && SHARE_CLASSES.contains(word) {
                result.share_class = true;
            } else if !first && RECEIPTS.contains(word) {
                result.share_class = true;
                result.receipt = true;
            } else {
                words.push(word);
            }
        }
        while matches!(words.last(), Some(&("SHS" | "SHARES"))) {
            words.pop();
        }
        if let [.., before, "A" | "B" | "C" | "D" | "H" | "PR"] = words[..] {
            // "SKF B", but not "S P A"
            if before.len() > 1 {
                result.share_class = true;
                words.pop();
            }
        }

        let mut strict: Vec<String> = Vec::new();
        let mut single = false;
        for (index, word) in words.iter().enumerate() {
            let and = index > 0 && matches!(words[index - 1], "&" | "AND" | "UND");
            match *word {
                "&" | "AND" | "UND" => {}
                // "Merck & Co" is not "Merck"
                "CO" | "COMPANY" if and => strict.push("&CO".to_string()),
                // "S.A." is "SA"
                letter if letter.len() == 1 && single => strict.last_mut().unwrap().push_str(letter),
                "HOLDINGS" | "HLDG" | "HLDGS" => strict.push("HOLDING".to_string()),
                "GRP" => strict.push("GROUP".to_string()),
                _ => strict.push(word.to_string()),
            }
            single = word.len() == 1 && *word != "&";
        }
        let all = strict.clone();
        result.full = without_umlauts(&all.join(" ").replace("&CO", "COMPANY"));
        strict.retain(|word| !LEGAL_FORMS.contains(word.as_str()));
        if strict.is_empty() {
            strict.clone_from(&all);
        }
        result.cut_off = name.trim().len() >= 26
            && all.last().is_some_and(|last| !LEGAL_FORMS.contains(last.as_str()) && fold(name).ends_with(last));

        let loose = strict.iter().filter(|word| !matches!(word.as_str(), "HOLDING" | "GROUP" | "&CO"));
        let loose: String = loose.map(|word| if word.len() > 3 { word.trim_end_matches('S') } else { word }).collect();
        result.loose = without_umlauts(&loose);
        result.strict = strict.join(" ");
        if result.loose.is_empty() {
            result.loose.clone_from(&result.strict);
        }
        result
    }
}

/// "MUENCHENER" and "Münchener", which is folded to "MUNCHENER", are the same.
fn without_umlauts(name: &str) -> String {
    name.replace("AE", "A").replace("OE", "O").replace("UE", "U")
}

/// Upper case without accents and punctuation, so that "L'Oréal" is found as "LOREAL".
pub fn fold(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    for character in text.chars().flat_map(char::to_uppercase) {
        match character {
            'A'..='Z' | '0'..='9' => folded.push(character),
            '\'' | '’' | '`' | '´' => {}
            'À'..='Å' => folded.push('A'),
            'Æ' => folded.push_str("AE"),
            'Ç' => folded.push('C'),
            'È'..='Ë' => folded.push('E'),
            'Ì'..='Ï' => folded.push('I'),
            'Ñ' => folded.push('N'),
            'Ò'..='Ö' | 'Ø' => folded.push('O'),
            'Ù'..='Ü' => folded.push('U'),
            '&' => folded.push_str(" & "),
            other if other.is_alphanumeric() => folded.push(other),
            _ => folded.push(' '),
        }
    }
    folded.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The words of a name without what some issuers append: "USD0.001", "CNY 1.0000", "NPV".
fn without_par_value(name: &str) -> Vec<&str> {
    let is_currency = |word: &str| CURRENCIES.contains(word.to_uppercase().as_str());
    let is_number = |word: &str| word.parse::<f64>().is_ok();
    let mut words = Vec::new();
    let mut rest = name.split_whitespace().peekable();
    while let Some(word) = rest.next() {
        let glued = word.get(..3).is_some_and(is_currency) && word.get(3..).is_some_and(is_number);
        let apart = is_currency(word) && rest.peek().is_some_and(|next| is_number(next) || *next == "NPV");
        if glued && words.last() == Some(&"COM") {
            words.pop();
        }
        if apart {
            rest.next();
        } else if !glued && word != "NPV" {
            words.push(word);
        }
    }
    words
}

/// A name to show. Many issuers write everything in capitals: "ELI LILLY & CO" becomes "Eli Lilly & Co".
pub fn readable(name: &str) -> String {
    let words = without_par_value(name);
    if name.chars().any(char::is_lowercase) {
        return words.join(" ");
    }
    let capitalised = |word: &str| -> String {
        let is_short_form = word.contains('&') || !word.contains(['A', 'E', 'I', 'O', 'U', 'Y']) && word != "LTD";
        if is_short_form || CAPITALS.contains(word) {
            return word.to_string();
        }
        let mut characters = word.chars();
        let first = characters.next().into_iter();
        first.chain(characters.flat_map(char::to_lowercase)).collect()
    };
    words
        .iter()
        .enumerate()
        .map(|(index, word)| match *word {
            "OF" | "AND" | "THE" | "DE" | "DES" | "DU" | "ET" | "UND" if index > 0 => word.to_lowercase(),
            "PLC" => "plc".to_string(),
            _ => word.split('-').map(capitalised).collect::<Vec<_>>().join("-"),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The company behind a class of its shares: "Alphabet Inc. Class C" is "Alphabet Inc."
pub fn without_share_class(name: &str) -> &str {
    let upper = name.to_ascii_uppercase();
    let end = [" CLASS ", "-CLASS ", " CL ", "-CL ", " SERIES "].iter().filter_map(|class| upper.find(class)).min();
    name[..end.unwrap_or(name.len())].trim_end()
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case("Apple Inc.", "APPLE INC USD0.00001")]
    #[case("MASTERCARD INC CLASS A", "Mastercard Incorporated")]
    #[case("TELEFONAKTIEBOLAGET LM ERICSSON B", "Telefonaktiebolaget LM Ericsson Class B")]
    #[case("Intesa Sanpaolo S.p.A.", "INTESA SANPAOLO")]
    #[case("L'Oréal SA", "LOREAL")]
    #[case("CK Hutchison Hldgs", "CK HUTCHISON HOLDINGS LTD")]
    #[case("Tencent Holdings Ltd. Sponsored ADR", "TENCENT HOLDINGS")]
    #[case("Procter & Gamble Co", "PROCTER AND GAMBLE")]
    #[case("PING AN INSURANCE H CNY1.0", "Ping An Insurance Class H")]
    fn the_same_name_written_differently(#[case] one: &str, #[case] other: &str) {
        assert_eq!(Name::of(one).strict, Name::of(other).strict);
    }

    #[rstest]
    #[case("Merck & Co. Inc.", "Merck KGaA")]
    #[case("SoftBank Corp", "SoftBank Group Corp")]
    #[case("Samsung Electronics", "Samsung Electro-Mechanics")]
    #[case("Bank of America", "Bank of Ireland")]
    fn names_that_only_look_alike(#[case] one: &str, #[case] other: &str) {
        assert_ne!(Name::of(one).strict, Name::of(other).strict);
    }

    #[test]
    fn a_name_is_never_empty() {
        assert_eq!(Name::of("SE").strict, "SE");
        assert_eq!(Name::of("Holding").loose, "HOLDING");
        assert_eq!(Name::of("").strict, "");
    }

    #[rstest]
    #[case("ELI LILLY & CO", "Eli Lilly & Co")]
    #[case("JPMORGAN CHASE & CO", "Jpmorgan Chase & Co")]
    #[case("SAP", "SAP")]
    #[case("LVMH", "LVMH")]
    #[case("BANK OF AMERICA CORP", "Bank of America Corp")]
    #[case("COCA-COLA", "Coca-Cola")]
    #[case("AT&T INC", "AT&T Inc")]
    #[case("SHELL PLC EUR0.07", "Shell plc")]
    #[case("Shell PLC", "Shell PLC")]
    fn capitals_become_readable(#[case] name: &str, #[case] expected: &str) {
        assert_eq!(readable(name), expected);
    }

    #[test]
    fn a_share_class_is_not_part_of_the_company() {
        assert_eq!(without_share_class("Alphabet Inc. Class C"), "Alphabet Inc.");
        assert_eq!(without_share_class("ALPHABET INC-CL A"), "ALPHABET INC");
        assert_eq!(without_share_class("Classic Cars"), "Classic Cars");
    }
}
