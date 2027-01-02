//! One English name for the countries, sectors and asset classes that every issuer calls differently.

use std::{
    collections::HashMap,
    sync::LazyLock,
};

/// ISO code, name, other names
const COUNTRIES: &str = "
AE; United Arab Emirates; Vereinigte Arabische Emirate; UAE
AR; Argentina; Argentinien
AT; Austria; Österreich
AU; Australia; Australien
BE; Belgium; Belgien
BM; Bermuda
BR; Brazil; Brasilien
CA; Canada; Kanada
CH; Switzerland; Schweiz
CL; Chile
CN; China; Volksrepublik China; China, People's Republic of
CO; Colombia; Kolumbien
CZ; Czech Republic; Tschechien; Tschechische Republik; Czechia
DE; Germany; Deutschland; Bundesrepublik Deutschland
DK; Denmark; Dänemark
EG; Egypt; Ägypten
ES; Spain; Spanien
EU; European Union; Europäische Union; Eurozone
FI; Finland; Finnland
FR; France; Frankreich
GB; United Kingdom; Vereinigtes Königreich; Großbritannien; Großbritannien (UK); Great Britain; UK
GR; Greece; Griechenland
HK; Hong Kong; Hongkong; Hong Kong SAR
HU; Hungary; Ungarn
ID; Indonesia; Indonesien
IE; Ireland; Irland; Republic of Ireland
IL; Israel
IN; India; Indien
IS; Iceland; Island
IT; Italy; Italien
JP; Japan
KR; South Korea; Südkorea; Korea; Korea, Republic of; Republic of Korea; Republik Korea; Korea (South)
KW; Kuwait
KY; Cayman Islands; Kaimaninseln; Cayman-Inseln
LU; Luxembourg; Luxemburg
MO; Macau; Macao
MX; Mexico; Mexiko
MY; Malaysia
NL; Netherlands; Niederlande; The Netherlands
NO; Norway; Norwegen
NZ; New Zealand; Neuseeland
PE; Peru
PH; Philippines; Philippinen
PL; Poland; Polen
PT; Portugal
QA; Qatar; Katar
RO; Romania; Rumänien
RU; Russia; Russland; Russian Federation; Russische Föderation
SA; Saudi Arabia; Saudi-Arabien
SE; Sweden; Schweden
SG; Singapore; Singapur
TH; Thailand
TR; Turkey; Türkei; Türkiye
TW; Taiwan; Taiwan, Province of China; Taiwan (Republic of China)
US; United States; Vereinigte Staaten; Vereinigte Staaten von Amerika; United States of America; USA
VN; Vietnam; Viet Nam
ZA; South Africa; Südafrika
";

pub const CASH_AND_DERIVATIVES: &str = "Cash and derivatives";

/// The eleven GICS sectors, and what is not a sector
const SECTORS: &str = "
Communication Services; Communication; Communications; Telecommunication Services; Telecommunications; Kommunikation; \
Kommunikationsdienste; Kommunikationsdienstleistungen; Telekommunikation; Telekommunikationsdienste
Consumer Discretionary; Consumer Cyclical; Consumer Cyclicals; Zyklische Konsumgüter; Nicht-Basiskonsumgüter
Consumer Staples; Consumer Defensive; Consumer Non-Cyclicals; Nichtzyklische Konsumgüter; Basiskonsumgüter
Energy; Energie
Financials; Financial; Financial Services; Finanzen; Finanzwesen; Finanzdienstleistungen; Finanzunternehmen
Health Care; Healthcare; Gesundheitswesen; Gesundheitsversorgung; Gesundheit
Industrials; Industrial; Industrie; Industrieunternehmen; Industriegüter
Information Technology; IT; Technology; Informationstechnologie; Informationstechnik; Technologie
Materials; Basic Materials; Material; Materialien; Grundstoffe; Roh-, Hilfs- & Betriebsstoffe; Werkstoffe
Real Estate; Immobilien
Utilities; Versorger; Versorgungsunternehmen; Versorgungsbetriebe
Cash and derivatives; Cash and/or Derivatives; Cash; Derivatives; Barmittel & Derivate; Barmittel und/oder Derivate; \
Barmittel
";

const ASSET_CLASSES: &str = "
Equity; Equities; Stock; Stocks; Common Stock; Preferred Stock; Shares; Aktie; Aktien; Stammaktien; Vorzugsaktien; \
ADR; GDR; Depositary Receipt; Depositary Receipts; REIT
Bond; Bonds; Fixed Income; Anleihe; Anleihen; Renten
Cash; Barmittel; Bargeld; Currency; Cash Collateral and Margins; Cash and/or Derivatives; Barmittel und/oder Derivate
Money market; Geldmarkt; Money Market Fund
Derivatives; Derivative; Derivat; Derivate; Future; Futures; Forward; Forwards; FX; FX Forward; Option; Options; \
Swap; Swaps; Devisentermingeschäfte
Commodity; Commodities; Rohstoffe; Gold
Crypto; Cryptocurrency; Cryptocurrencies; Kryptowährung; Kryptowährungen
Real estate; Immobilien
Other; Others; Andere; Sonstige; Sonstiges
";

/// What issuers write if they have nothing to say
const NOTHING: [&str; 7] = ["", "unassigned", "unknown", "unbekannt", "none", "nichtzugeordnet", "notapplicable"];

/// Places companies are registered in without working there
const REGISTRATION_ONLY: [&str; 14] =
    ["IE", "LU", "KY", "BM", "JE", "GG", "NL", "CW", "VG", "MH", "IM", "PA", "LR", "GI"];

/// From every spelling, and from the name itself, to the name that is used here
type Names = HashMap<String, &'static str>;

fn names(table: &'static str, name_column: usize) -> Names {
    let mut names = Names::new();
    for line in table.lines().filter(|line| !line.is_empty()) {
        let spellings: Vec<&str> = line.split(';').map(str::trim).collect();
        let name = spellings[name_column];
        names.insert(name.to_string(), name);
        names.extend(spellings.iter().map(|spelling| (key(spelling), name)));
    }
    names
}

fn key(text: &str) -> String {
    text.chars().filter(|character| character.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The common name; an unknown one stays as it is.
fn common<'a>(names: &Names, text: &'a str) -> Option<&'a str> {
    // most are translated already
    if let Some(name) = names.get(text) {
        return Some(name);
    }
    let key = key(text);
    if NOTHING.contains(&key.as_str()) {
        return None;
    }
    Some(names.get(&key).copied().unwrap_or(text.trim()))
}

static COUNTRY_NAMES: LazyLock<Names> = LazyLock::new(|| names(COUNTRIES, 1));
static SECTOR_NAMES: LazyLock<Names> = LazyLock::new(|| names(SECTORS, 0));
static ASSET_CLASS_NAMES: LazyLock<Names> = LazyLock::new(|| names(ASSET_CLASSES, 0));

pub fn country(text: &str) -> Option<&str> {
    common(&COUNTRY_NAMES, text)
}

pub fn sector(text: &str) -> Option<&str> {
    common(&SECTOR_NAMES, text)
}

pub fn asset_class(text: &str) -> Option<&str> {
    common(&ASSET_CLASS_NAMES, text)
}

/// Is this, as returned by [`sector`], one of the sectors companies are sorted into?
pub fn is_company_sector(sector: &str) -> bool {
    sector != CASH_AND_DERIVATIVES && SECTOR_NAMES.contains_key(sector)
}

/// The country that issued the ISIN, unless it says little about the company.
pub fn country_of_isin(isin: &str) -> Option<&'static str> {
    let code = isin.get(..2).filter(|code| !REGISTRATION_ONLY.contains(code))?;
    COUNTRY_NAMES.get(&code.to_lowercase()).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issuers_agree_after_translation() {
        for name in ["Vereinigte Staaten", "Vereinigte Staaten von Amerika", "UNITED STATES", "us", "USA"] {
            assert_eq!(country(name), Some("United States"), "{name}");
        }
        assert_eq!(country("Großbritannien (UK)"), Some("United Kingdom"));
        assert_eq!(country("Atlantis "), Some("Atlantis"));
        for name in ["IT", "Informationstechnologie", "Technology"] {
            assert_eq!(sector(name), Some("Information Technology"), "{name}");
        }
        assert_eq!(sector("Nicht-Basiskonsumgüter"), Some("Consumer Discretionary"));
        assert_eq!(sector("Nichtzyklische Konsumgüter"), Some("Consumer Staples"));
        assert_eq!(sector("Barmittel & Derivate"), Some(CASH_AND_DERIVATIVES));
        assert_eq!(asset_class("Aktien"), Some("Equity"));
        assert_eq!(asset_class("Cash Collateral and Margins"), Some("Cash"));
        assert_eq!(asset_class("Futures"), Some("Derivatives"));
        for nothing in ["-", "", "Unassigned", "unbekannt"] {
            assert_eq!((country(nothing), sector(nothing), asset_class(nothing)), (None, None, None), "{nothing}");
        }
    }

    #[test]
    fn an_isin_only_tells_the_country_where_companies_work() {
        assert_eq!(country_of_isin("DE0007164600"), Some("Germany"));
        assert_eq!(country_of_isin("KYG875721634"), None);
        assert_eq!(country_of_isin("IE00B4BNMY34"), None);
        assert_eq!(country_of_isin("XS0000000009"), None);
    }
}
