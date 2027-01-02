//! Reading what a fund consists of from the files issuers publish.

pub(super) mod files;
pub(super) mod labels;
mod values;

use std::path::Path;

use base64::{
    prelude::BASE64_STANDARD,
    Engine,
};
use chrono::NaiveDate;
use diesel::{
    prelude::*,
    sqlite::SqliteConnection,
};

use self::files::Table;
use super::{
    inputs::*,
    model::*,
    store::*,
    types::*,
};
use crate::schema::securities;

pub fn import_fund_holdings(
    connection: &mut SqliteConnection,
    input: ImportHoldingsInput,
) -> Result<HoldingsSummary> {
    let isin = check_isin(&input.isin)?;
    let fund = security_by_isin(connection, &isin)?
        .ok_or_else(|| format!("no security with the ISIN {isin} is known yet, record a position of it first"))?;
    if !matches!(fund.kind, SecurityKind::Fund | SecurityKind::Other) {
        return Err(format!("{} is not a fund but of kind {}", fund.name, fund.kind));
    }

    let (content, file_name) = match (&input.path, &input.content_base64) {
        (Some(path), None) => {
            (files::read(path)?, Path::new(path).file_name().map(|name| name.to_string_lossy().into_owned()))
        }
        (None, Some(content)) => {
            (BASE64_STANDARD.decode(content.trim()).map_err(|error| format!("content_base64: {error}"))?, None)
        }
        _ => return Err("give either path or content_base64".to_string()),
    };
    let mut file = read(&content)?;
    let as_of = input.as_of.or(file.as_of);
    let source = input.source.or(file_name);

    let total_weight: f64 = file.holdings.iter().map(|holding| holding.weight).sum();
    let with_isin = file.holdings.iter().filter(|holding| holding.isin.is_some()).count();
    let percent = total_weight * 100.0;
    let mut warnings = Vec::new();
    if total_weight < 0.98 {
        warnings.push(format!(
            "The holdings explain only {percent:.1} % of the fund, maybe the file lists only the largest ones. The rest \
             is shown as not broken down."
        ));
    }
    if total_weight > 1.02 {
        warnings.push(format!("The weights add up to {percent:.1} %. They are scaled down to 100 %."));
    }
    if with_isin * 2 < file.holdings.len() {
        warnings.push(format!(
            "{} of {} holdings have no ISIN. They are matched with other funds by name.",
            file.holdings.len() - with_isin,
            file.holdings.len()
        ));
    }
    if as_of.is_none() {
        warnings.push("The file does not say from which day the holdings are. Give as_of.".to_string());
    }
    if !file.funds.is_empty() && !file.funds.contains(&isin) {
        warnings.push(format!("The file is about {}, not about {isin}. Say so in source.", file.funds.join(", ")));
    }
    warnings.append(&mut file.warnings);

    connection
        .transaction::<_, Failure, _>(|connection| {
            save_holdings(connection, fund.id, &file.holdings)?;
            diesel::update(securities::table.find(fund.id))
                .set((
                    securities::kind.eq(SecurityKind::Fund),
                    securities::holdings_as_of.eq(as_of),
                    securities::holdings_source.eq(source),
                ))
                .execute(connection)?;
            Ok(())
        })
        .map_err(|failure| failure.0)?;

    Ok(HoldingsSummary {
        fund: fund.data.name,
        holdings: file.holdings.len() as i32,
        total_weight: round_share(total_weight),
        with_isin: with_isin as i32,
        as_of,
        warnings,
    })
}

#[derive(Debug, Default)]
struct HoldingsFile {
    holdings: Vec<Holding>,
    as_of: Option<Day>,
    /// ISINs named above the table
    funds: Vec<String>,
    warnings: Vec<String>,
}

fn read(content: &[u8]) -> Result<HoldingsFile> {
    let tables = files::tables(content)?;
    let (table, head, columns) = tables
        .iter()
        .filter_map(|table| {
            let found = table.rows.iter().enumerate().find_map(|(index, row)| Some((index, Columns::find(row)?)));
            found.map(|(index, columns)| (table, index, columns))
        })
        .rev() // of equally good ones the last wins, which is the first table then
        .max_by_key(|(_, _, columns)| columns.count())
        .ok_or("found no table with a name and a weight column, e.g. 'Name' and 'Weight (%)'")?;
    let (preamble, rows) = (&table.rows[..head], &table.rows[head + 1..]);

    let mut holdings = Vec::new();
    let mut values = Vec::new();
    let mut decimals = 0;
    let mut unreadable = Vec::new();
    for row in rows {
        let cell = |column: Option<usize>| column.and_then(|column| row.get(column)).map_or("", String::as_str);
        let text = |column| Some(cell(column).to_string()).filter(|text| !is_blank(text));
        let isin = check_isin(cell(columns.isin)).ok();
        let ticker = text(columns.ticker);
        let Some(name) = text(Some(columns.name)).or_else(|| isin.clone()) else { continue };
        let weight = cell(Some(columns.weight));
        if is_blank(weight) || (isin.is_none() && ticker.is_none() && is_total(&name)) {
            continue;
        }
        decimals = decimals.max(weight.trim_end_matches(['%', ' ']).rsplit_once([',', '.']).map_or(0, |(_, part)| part.len()));
        let Some(weight) = number(weight) else {
            unreadable.push(name);
            continue;
        };
        values.push(cell(columns.market_value));
        let common = |column, translate: fn(&str) -> Option<&str>| translate(cell(column)).map(str::to_string);
        holdings.push(Holding {
            isin,
            name,
            ticker,
            weight,
            country: common(columns.country, labels::country),
            sector: common(columns.sector, labels::sector),
            asset_class: common(columns.asset_class, labels::asset_class),
        });
    }

    let percent_signs = rows.iter().any(|row| row.get(columns.weight).is_some_and(|weight| weight.ends_with('%')));
    let weight_unit = |sum: f64| weight_unit(sum, percent_signs, &table.rows[head][columns.weight]);
    let sum = |holdings: &[Holding]| -> f64 { holdings.iter().map(|holding| holding.weight).sum() };
    let mut warnings = Vec::new();
    if let Some(total) = total_by_weight(&holdings, sum(&holdings), weight_unit) {
        values.remove(total);
        warnings.push(format!(
            "{} was left out as a total: the other rows already are the whole fund.",
            holdings.remove(total).name
        ));
    }
    let unit = weight_unit(sum(&holdings));
    holdings.iter_mut().for_each(|holding| holding.weight *= unit);
    if sum(&holdings) > 1.5 {
        return Err(format!(
            "the weights add up to {:.1} %, so some rows seem to contain others. Remove those and import the file again",
            sum(&holdings) * 100.0
        ));
    }

    match values::exact_weights(&holdings, &values, unit * 0.5 / 10f64.powi(decimals as i32)) {
        Some(Ok(weights)) => holdings.iter_mut().zip(weights).for_each(|(holding, weight)| holding.weight = weight),
        Some(Err(warning)) => warnings.push(warning),
        None => {}
    }
    holdings.retain(|holding| holding.weight != 0.0);
    if holdings.is_empty() {
        return Err("the table of holdings is empty".to_string());
    }
    if let Some(first) = unreadable.first() {
        warnings.push(format!("{} rows have no readable weight and were left out, e.g. {first}.", unreadable.len()));
    }
    Ok(HoldingsFile {
        holdings,
        as_of: date_of(table, preamble),
        funds: preamble.iter().flatten().filter_map(|cell| check_isin(cell).ok()).collect(),
        warnings,
    })
}

/// What a weight of 1 in the file stands for. Percentages and fractions look the same, so the sum has to help.
fn weight_unit(sum: f64, percent_signs: bool, title: &str) -> f64 {
    let says_percent = title.contains('%') || label(title).contains("percent");
    // a complete list of fractions stays one under any title: spreadsheets show 0.05 as 5 %
    let fractions = !percent_signs && ((0.9..=1.1).contains(&sum) || (!says_percent && sum <= 1.5));
    if fractions {
        1.0
    } else {
        0.01
    }
}

/// Does the name say that the row adds up others, e.g. "Total Net Assets"? "TOTAL SA" is a company.
fn is_total(name: &str) -> bool {
    const TOTAL: &str = "total totals subtotal sum summe gesamt gesamtsumme insgesamt zwischensumme gesamtwert \
                         gesamtvermögen gesamtgewichtung";
    const OF_WHAT: &str = "grand net nav value weight assets asset fund funds portfolio positions securities equity \
                           equities stocks shares bonds cash derivatives top largest of the all fonds fondsvermögen \
                           nettofondsvermögen nettovermögen vermögen gewichtung positionen wertpapiere aktien anleihen \
                           barmittel derivate größten der des die aller alle zehn im in und and";
    let one_of = |words: &str, word: &str| words.split_whitespace().any(|other| other == word);
    let label = label(name);
    let mut words = label.split(' ').filter(|word| word.parse::<u32>().is_err());
    words.clone().any(|word| one_of(TOTAL, word)) && words.all(|word| one_of(TOTAL, word) || one_of(OF_WHAT, word))
}

/// A row that alone is the whole fund although the others already are, whatever it is called. Two halves are not.
fn total_by_weight(holdings: &[Holding], sum: f64, weight_unit: impl Fn(f64) -> f64) -> Option<usize> {
    let is_whole = |weight: f64| (0.98..=1.02).contains(&weight);
    holdings.iter().position(|holding| {
        let others = sum - holding.weight;
        let unit = weight_unit(others);
        holding.isin.is_none() && holding.ticker.is_none() && is_whole(others * unit) && is_whole(holding.weight * unit)
    })
}

// What issuers call their columns, best first
const NAME: &[&str] = &[
    "name",
    "full name",
    "security name",
    "holding name",
    "bezeichnung",
    "security description",
    "description",
    "security",
    "wertpapier",
    "holding",
    "holdings",
    "company",
    "unternehmen",
    "issuer name",
    "issuer",
    "emittent",
];
const WEIGHT: &[&str] = &[
    "weight",
    "weighting",
    "weight percent",
    "weight in",
    "percent of fund",
    "of fund",
    "of net assets",
    "percent of net assets",
    "portfolio weight",
    "gewichtung",
    "gewichtung in",
    "gewicht",
    "gewicht in",
    "anteil",
    "anteil in",
    "anteil am fondsvermögen",
];
const ISIN: &[&str] = &["isin", "isin code"];
const TICKER: &[&str] = &["ticker", "issuer ticker", "emittententicker", "ticker symbol", "symbol", "bloomberg ticker"];
const COUNTRY: &[&str] = &[
    "country",
    "location",
    "trade country name",
    "country name",
    "country of risk",
    "issuer country",
    "land",
    "standort",
    "herkunftsland",
];
const SECTOR: &[&str] = &[
    "sector",
    "sector classification",
    "gics sector",
    "sektor",
    "branche",
    "industry classification",
    "industry",
    "industrie",
];
const ASSET_CLASS: &[&str] =
    &["asset class", "asset type", "type of security", "security type", "anlageklasse", "wertpapierart"];
// not what a future stands for ("Notional Value", "Nominalwert")
const MARKET_VALUE: &[&str] = &[
    "market value",
    "market value base",
    "market value usd",
    "market value eur",
    "market value gbp",
    "market value us",
    "marktwert",
    "marktwert eur",
    "marktwert in eur",
    "marktwert usd",
    "marktwert in usd",
    "kurswert",
];

#[derive(Debug)]
struct Columns {
    name: usize,
    weight: usize,
    isin: Option<usize>,
    ticker: Option<usize>,
    country: Option<usize>,
    sector: Option<usize>,
    asset_class: Option<usize>,
    market_value: Option<usize>,
}

impl Columns {
    fn find(row: &[String]) -> Option<Self> {
        let titles: Vec<String> = row.iter().map(|title| label(title)).collect();
        let column = |names: &[&str]| names.iter().find_map(|name| titles.iter().position(|title| title == name));
        Some(Columns {
            name: column(NAME)?,
            weight: column(WEIGHT)?,
            isin: column(ISIN),
            ticker: column(TICKER),
            country: column(COUNTRY),
            sector: column(SECTOR),
            asset_class: column(ASSET_CLASS),
            market_value: column(MARKET_VALUE),
        })
    }

    fn count(&self) -> usize {
        [self.isin, self.ticker, self.country, self.sector, self.asset_class, self.market_value].iter().flatten().count()
    }
}

/// The words of a title in lower case, without units and punctuation: "Gewichtung (%)" is "gewichtung".
fn label(text: &str) -> String {
    let words: Vec<&str> = text.split(|character: char| !character.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
    words.join(" ").to_lowercase()
}

fn is_blank(text: &str) -> bool {
    text.chars().all(|character| matches!(character, '-' | '–' | '—' | ' '))
}

/// A weight with decimal comma or point. Weights have no thousands, so the last of both is the decimal one.
fn number(text: &str) -> Option<f64> {
    let text = text.trim_end_matches('%').trim().replace('−', "-");
    let plain = match text.rfind([',', '.']) {
        Some(decimal) => format!("{}.{}", text[..decimal].replace([',', '.'], ""), &text[decimal + 1..]),
        None => text,
    };
    plain.parse().ok().filter(|number: &f64| number.is_finite())
}

/// The day of the holdings as written above the table, or as the name of the sheet.
fn date_of(table: &Table, preamble: &[Vec<String>]) -> Option<Day> {
    let lines: Vec<String> = preamble.iter().map(|row| row.join(" ").trim().to_string()).collect();
    let says_as_of = |line: &&String| {
        let words = format!(" {} ", label(line));
        [" as of ", " per ", " stand ", " stichtag ", " datum "].iter().any(|hint| words.contains(hint))
    };
    // other dates, e.g. of the launch, are only told apart by their words
    let only_a_date = |line: &&String| label(line).split(' ').count() == 3;
    let named = lines.iter().filter(says_as_of).find_map(|line| date_in(line));
    named
        .or_else(|| lines.iter().filter(only_a_date).find_map(|line| date_in(line)))
        .or_else(|| date_in(&table.name))
}

/// The first date in a text, e.g. 30-Dec-2026, 30.Dez.2026, Dec 30, 2026, 30.12.2026 or 2026-12-30.
fn date_in(text: &str) -> Option<Day> {
    let label = label(text);
    let words: Vec<&str> = label.split(' ').collect();
    let number = |word: &str| word.parse::<u32>().ok();
    let year = |word: &str| (word.len() == 4).then(|| word.parse::<i32>().ok()).flatten();
    words.windows(3).find_map(|words| {
        let [a, b, c] = [words[0], words[1], words[2]];
        let (year, month, day) = match (year(a), year(c)) {
            (Some(year), _) => (year, number(b)?, number(c)?),
            (None, Some(year)) => match (month_named(a), month_named(b), number(a), number(b)) {
                (_, Some(month), Some(day), _) | (Some(month), _, _, Some(day)) => (year, month, day),
                // with slashes the order depends on the country
                (_, _, Some(a), Some(b)) if text.contains('/') && a != b => match (a > 12, b > 12) {
                    (true, false) => (year, b, a),
                    (false, true) => (year, a, b),
                    _ => return None,
                },
                (_, _, Some(day), Some(month)) => (year, month, day),
                _ => return None,
            },
            _ => return None,
        };
        NaiveDate::from_ymd_opt(year, month, day).map(Day)
    })
}

/// 1 for Jan, January, Januar
fn month_named(word: &str) -> Option<u32> {
    const MONTHS: [&[&str]; 12] = [
        &["january", "januar", "jänner"],
        &["february", "februar"],
        &["march", "märz", "mrz"],
        &["april"],
        &["may", "mai"],
        &["june", "juni"],
        &["july", "juli"],
        &["august"],
        &["september"],
        &["october", "oktober"],
        &["november"],
        &["december", "dezember"],
    ];
    let fits = |names: &&[&str]| names.iter().any(|name| name.starts_with(word));
    (word.len() >= 3).then(|| MONTHS.iter().position(fits)).flatten().map(|index| index as u32 + 1)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::json;

    use super::*;
    use crate::{
        database::test_connection,
        planning::{
            store,
            tools::run,
        },
    };

    fn day(text: &str) -> Option<Day> {
        Some(text.parse().unwrap())
    }

    /// Name, ISIN and weight in percent
    fn lines(file: &HoldingsFile) -> Vec<(&str, Option<&str>, f64)> {
        let percent = |weight: f64| (weight * 1e6).round() / 1e4;
        file.holdings.iter().map(|line| (line.name.as_str(), line.isin.as_deref(), percent(line.weight))).collect()
    }

    /// The layout of iShares: XML called .xls, several sheets, a bare ampersand, no ISIN.
    const XML: &str = r#"<?xml version="1.0"?>
<ss:Workbook xmlns:ss="urn:schemas-microsoft-com:office:spreadsheet">
<ss:Worksheet ss:Name="Fonds"><ss:Table>
<ss:Row><ss:Cell><ss:Data ss:Type="String">Example S&P Fund</ss:Data></ss:Cell></ss:Row>
<ss:Row><ss:Cell><ss:Data ss:Type="String">NAV per 31.Dez.2026</ss:Data></ss:Cell></ss:Row>
</ss:Table></ss:Worksheet>
<ss:Worksheet ss:Name="Positionen"><ss:Table>
<ss:Row><ss:Cell><ss:Data ss:Type="String">All</ss:Data></ss:Cell></ss:Row>
<ss:Row><ss:Cell><ss:Data ss:Type="String">30.Dez.2026</ss:Data></ss:Cell></ss:Row>
<ss:Row>
<ss:Cell><ss:Data ss:Type="String">Emittententicker</ss:Data></ss:Cell>
<ss:Cell><ss:Data ss:Type="String">Name</ss:Data></ss:Cell>
<ss:Cell><ss:Data ss:Type="String">Sektor</ss:Data></ss:Cell>
<ss:Cell><ss:Data ss:Type="String">Anlageklasse</ss:Data></ss:Cell>
<ss:Cell><ss:Data ss:Type="String">Marktwert</ss:Data></ss:Cell>
<ss:Cell><ss:Data ss:Type="String">Gewichtung (%)</ss:Data></ss:Cell>
</ss:Row>
<ss:Row>
<ss:Cell><ss:Data ss:Type="String">PNC</ss:Data></ss:Cell>
<ss:Cell><ss:Data ss:Type="String">PEN & CO</ss:Data></ss:Cell>
<ss:Cell><ss:Data ss:Type="String">Zyklische Konsumgüter&#160;</ss:Data></ss:Cell>
<ss:Cell><ss:Data ss:Type="String">Aktien</ss:Data></ss:Cell>
<ss:Cell><ss:Data ss:Type="String">USD 1.060</ss:Data></ss:Cell>
<ss:Cell><ss:Data ss:Type="String">106,04</ss:Data></ss:Cell>
</ss:Row>
<ss:Row>
<ss:Cell><ss:Data ss:Type="String">EUR</ss:Data></ss:Cell>
<ss:Cell><ss:Data ss:Type="String">EUR CASH</ss:Data></ss:Cell>
<ss:Cell><ss:Data ss:Type="String">Barmittel &amp; Derivate</ss:Data></ss:Cell>
<ss:Cell><ss:Data ss:Type="String">Geldmarkt</ss:Data></ss:Cell>
<ss:Cell ss:Index="6"><ss:Data ss:Type="String">-6,00</ss:Data></ss:Cell>
</ss:Row>
<ss:Row>
<ss:Cell><ss:Data ss:Type="String">ESH7</ss:Data></ss:Cell>
<ss:Cell><ss:Data ss:Type="String">S&amp;P500 EMINI MAR 27</ss:Data></ss:Cell>
<ss:Cell/><ss:Cell/><ss:Cell/>
<ss:Cell><ss:Data ss:Type="String">0,00</ss:Data></ss:Cell>
</ss:Row>
<ss:Row></ss:Row>
<ss:Row><ss:Cell><ss:Data ss:Type="String">Holdings can change.</ss:Data></ss:Cell></ss:Row>
</ss:Table></ss:Worksheet>
</ss:Workbook>"#;

    #[test]
    fn reads_the_xml_workbook_of_ishares() {
        let file = read(XML.as_bytes()).unwrap();
        assert_eq!(lines(&file), [("PEN & CO", None, 106.04), ("EUR CASH", None, -6.0)]);
        assert_eq!(file.as_of, day("2026-12-30"));
        assert!(file.warnings.is_empty(), "{:?}", file.warnings);
        let pen = &file.holdings[0];
        assert_eq!(pen.ticker.as_deref(), Some("PNC"));
        assert_eq!(pen.sector.as_deref(), Some("Consumer Discretionary"));
        assert_eq!(pen.asset_class.as_deref(), Some("Equity"));
        assert_eq!(file.holdings[1].sector.as_deref(), Some(labels::CASH_AND_DERIVATIVES));
        assert_eq!(file.holdings[1].asset_class.as_deref(), Some("Money market"));
    }

    /// The layout of Xtrackers: a numbered list of fractions shown as percent, dated by the name of the sheet.
    const XLSX: &str = "\
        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";

    #[test]
    fn reads_a_workbook_with_fractions() {
        let file = read(&BASE64_STANDARD.decode(XLSX).unwrap()).unwrap();
        let expected = [
            ("EXAMPLE SOFTWARE", Some("US0378331005"), 60.0),
            ("SAMPLE BANK AG", Some("DE0007164600"), 39.95),
            ("EURO CURRENCY", None, 0.05),
        ];
        assert_eq!(lines(&file), expected);
        assert_eq!(file.as_of, day("2026-12-30"));
        assert_eq!(file.holdings[1].country.as_deref(), Some("Germany"));
        assert_eq!(file.holdings[1].sector.as_deref(), Some("Financials"));
        assert_eq!(file.holdings[2].sector, None);
    }

    /// The layout of SPDR, as text.
    const SPDR: &str = "Fund Name:\tExample World Fund\nISIN:\tIE00DEM0WLD9\nInception:\t25-Sep-2009\n\
        Holdings As Of:\t31-Dec-2026\n\n\
        ISIN\tSecurity Name\tPercent of Fund\tTrade Country Name\tIndustry Classification\tSector Classification\n\
        US0378331005\tExample Inc.\t99.5\tUnited States\tSoftware\tInformation Technology\n\
        Unassigned\tU.S. Dollar\t0.5\tUnited States\tUnassigned\tUnassigned\n\
        Unassigned\tSwiss Franc\t-\tSwitzerland\tUnassigned\tUnassigned\n\
        \tTotal\t100\n\nMarketing communication\n";

    /// The layout of Invesco, as a table.
    #[test]
    fn reads_the_export_of_invesco() {
        let text = "Example UCITS ETF Acc\nData as of 31/12/2026\n\nFull name\tISIN\tWeight\n\
                    EXAMPLE INC USD0.00001\tUS0378331005\t0.9975\nCash and/or Derivatives\t\t0.0025\n";
        let file = read(text.as_bytes()).unwrap();
        assert_eq!(
            lines(&file),
            [("EXAMPLE INC USD0.00001", Some("US0378331005"), 99.75), ("Cash and/or Derivatives", None, 0.25)]
        );
        assert_eq!(file.as_of, day("2026-12-31"));
    }

    #[test]
    fn reads_what_stands_above_the_table_and_ignores_the_rest() {
        let file = read(SPDR.as_bytes()).unwrap();
        assert_eq!(lines(&file), [("Example Inc.", Some("US0378331005"), 99.5), ("U.S. Dollar", None, 0.5)]);
        assert_eq!(file.as_of, day("2026-12-31"));
        assert_eq!(file.funds, ["IE00DEM0WLD9"]);
        assert_eq!(file.holdings[0].sector.as_deref(), Some("Information Technology"));
    }

    #[rstest]
    #[case::semicolon("Bezeichnung;ISIN;Gewichtung\nMüller AG;DE0007164600;4,84%\nMeier SE;-;1,16 %")]
    #[case::comma("Name,ISIN,Weight (%)\nMüller AG,DE0007164600,4.84\nMeier SE,,\"1,16\"")]
    #[case::quoted("\"Holding\",\"ISIN\",\"% of Net Assets\"\r\n\"Müller AG\",DE0007164600,\"4.84\"\r\nMeier SE,x,1.16")]
    #[case::fractions("Name\tISIN\tWeight\nMüller AG\tDE0007164600\t0.0484\nMeier SE\tDE0007164601\t1.16E-02")]
    fn reads_the_largest_holdings_in_any_notation(#[case] text: &str) {
        let utf16: Vec<u8> = [0xfeff].into_iter().chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect();
        let latin1: Vec<u8> = text.chars().map(|character| character as u8).collect();
        for content in [text.as_bytes().to_vec(), format!("\u{feff}{text}").into_bytes(), utf16, latin1] {
            let file = read(&content).unwrap();
            assert_eq!(lines(&file), [("Müller AG", Some("DE0007164600"), 4.84), ("Meier SE", None, 1.16)]);
        }
    }

    #[test]
    fn a_complete_list_of_fractions_may_say_percent() {
        let file = read(b"Name,Weight (%)\nA,0.7\nB,0.3").unwrap();
        assert_eq!(lines(&file), [("A", None, 70.0), ("B", None, 30.0)]);
        // but one percent is one percent
        let file = read(b"Name,Weight\nA,0.7%\nB,0.3%").unwrap();
        assert_eq!(lines(&file), [("A", None, 0.7), ("B", None, 0.3)]);
    }

    #[rstest]
    #[case::exact_to_the_last_company(
        "Name;Marktwert;Gewichtung (%)\nBig;EUR 998.460;99,85\nSmall;EUR 1.500;0,15\nTiny;EUR 40;0,00",
        &[("Big", 99.846), ("Small", 0.15), ("Tiny", 0.004)]
    )]
    #[case::debt(
        "Name,Market Value (USD),Weight (%),Sector\nA,1002040,100.20\nUSD CASH,-2040,-0.20,Cash and/or Derivatives",
        &[("A", 100.204), ("USD CASH", -0.204)]
    )]
    // a future is worth nothing, whatever the amount it stands for
    #[case::future(
        "Name,Market Value,Weight (%),Sector\nA,600040,60.00\nB,394960,39.50\n\
         USD CASH,5000,0.50,Cash and/or Derivatives\nINDEX MAR 27,50000,0.00,Cash and/or Derivatives",
        &[("A", 60.004), ("B", 39.496), ("USD CASH", 0.5)]
    )]
    // the values say nothing about the other 94 %
    #[case::only_the_largest("Name,Market Value,Weight (%)\nA,48404,4.84\nB,11596,1.16", &[("A", 4.84), ("B", 1.16)])]
    #[case::several_currencies("Name,Market Value,Weight (%)\nA,USD 7004,70.00\nB,EUR 2996,30.00", &[("A", 70.0), ("B", 30.0)])]
    #[case::a_value_is_missing("Name,Market Value,Weight (%)\nA,7004,70.00\nB,,30.00", &[("A", 70.0), ("B", 30.0)])]
    fn market_values_are_more_exact_than_rounded_weights(#[case] text: &str, #[case] expected: &[(&str, f64)]) {
        let file = read(text.as_bytes()).unwrap();
        assert_eq!(lines(&file).into_iter().map(|(name, _, weight)| (name, weight)).collect::<Vec<_>>(), expected);
        assert!(file.warnings.is_empty(), "{:?}", file.warnings);
    }

    #[rstest]
    #[case("Gesamtsumme")]
    #[case("Total Net Assets")]
    #[case("TOTAL FUND")]
    #[case("Summe Fondsvermögen")]
    #[case("Summe der 2 größten Positionen")]
    // not known as a word for it, but it alone is as much as all others
    #[case("Endbetrag")]
    fn a_row_that_adds_up_the_others_is_not_a_company(#[case] total: &str) {
        for (apple, microsoft, all) in [("60,00", "40,00", "100,00"), ("60,02%", "39,99%", "100,00%"), ("0,6", "0,4", "1")] {
            let rows = [format!("Apple;US0378331005;{apple}"), format!("Microsoft;;{microsoft}"), format!("{total};;{all}")];
            for order in [[0, 1, 2], [2, 0, 1]] {
                let text = format!("Name;ISIN;Gewichtung\n{}", order.map(|row| rows[row].as_str()).join("\n"));
                let file = read(text.as_bytes()).unwrap();
                let names: Vec<&str> = file.holdings.iter().map(|holding| holding.name.as_str()).collect();
                assert_eq!(names, ["Apple", "Microsoft"], "{text}");
                assert!((file.holdings[0].weight - 0.6).abs() < 0.001, "{text}");
                // what was left out by its weight alone has to be said
                let warned = file.warnings.iter().any(|warning| warning.contains(total));
                assert_eq!(warned, total == "Endbetrag", "{:?}", file.warnings);
            }
        }
    }

    #[rstest]
    #[case::two_halves("A,,,50\nB,,,50", 2)]
    #[case::two_halves_one_of_them_called_total("TOTAL SA,,,50\nB,,,50", 2)]
    #[case::total_with_a_ticker("Total,,FP,50\nB,,,50", 2)]
    #[case::the_sum_of_the_others_by_chance("A,,,10\nB,,,15\nC,,,25", 3)]
    #[case::a_fund_with_a_single_holding("Master Fund,,,100", 1)]
    #[case::borrowed_money("A,,,100\nB,,,30\nEUR CASH,,,-30", 3)]
    fn a_company_is_never_taken_for_a_total(#[case] rows: &str, #[case] count: usize) {
        let file = read(format!("Name,ISIN,Ticker,Weight (%)\n{rows}").as_bytes()).unwrap();
        assert_eq!(file.holdings.len(), count, "{:?}", file.holdings);
    }

    #[test]
    fn a_list_that_counts_everything_twice_is_refused() {
        let error = read(b"Name,Weight (%)\nA,60\nB,30\nTech,90\nUSD CASH,10").unwrap_err();
        assert!(error.contains("190.0 %"), "{error}");
    }

    #[test]
    fn market_values_that_contradict_the_weights_are_not_used() {
        let file = read(b"Name,Market Value,Weight (%)\nA,7010,70.00\nB,2950,30.00\nC,40,0.00").unwrap();
        assert_eq!(lines(&file), [("A", None, 70.0), ("B", None, 30.0)]);
        let [warning] = &file.warnings[..] else { panic!("{:?}", file.warnings) };
        assert!(warning.contains("A: 70.10 % instead of 70.00 %"), "{warning}");
    }

    #[rstest]
    #[case("Fund Holdings as of 30-Dec-2026", "2026-12-30")]
    #[case("Per 30.Dez.2026", "2026-12-30")]
    #[case("1. März 2026", "2026-03-01")]
    #[case("30.Sept.2026", "2026-09-30")]
    #[case("Dec 30, 2026", "2026-12-30")]
    #[case("04.12.2026", "2026-12-04")]
    #[case("12/30/2026", "2026-12-30")]
    #[case("2026-12-30", "2026-12-30")]
    fn finds_dates(#[case] text: &str, #[case] expected: &str) {
        assert_eq!(date_in(text), day(expected));
    }

    #[test]
    fn a_doubtful_date_is_none() {
        assert_eq!(date_in("04/12/2026"), None);
        assert_eq!(date_in("The top 10 of 2026"), None);
        // the launch of the fund is not the day of the holdings
        assert_eq!(read(b"Launched,25-Sep-2009\nName,Weight\nA,1").unwrap().as_of, None);
    }

    #[test]
    fn what_is_not_a_list_of_holdings_is_refused() {
        for content in ["", "Date,Price\n2026-12-30,5", "<!DOCTYPE html><html></html>", "PK broken", "Name,Weight\n"] {
            assert!(read(content.as_bytes()).is_err(), "{content}");
        }
    }

    fn with_fund(kind: &str) -> SqliteConnection {
        let mut connection = test_connection();
        run(&mut connection, "set_account", json!({ "name": "Depot", "kind": "depot" })).unwrap();
        let position =
            json!({ "account": "Depot", "isin": "IE00DEM0WLD9", "name": "World", "kind": kind, "value": 100 });
        run(&mut connection, "set_position", position).unwrap();
        connection
    }

    fn input(content: &str) -> ImportHoldingsInput {
        ImportHoldingsInput {
            isin: "ie00dem0wld9".to_string(),
            content_base64: Some(BASE64_STANDARD.encode(content)),
            ..Default::default()
        }
    }

    #[test]
    fn importing_again_replaces_everything() {
        let mut connection = with_fund("other");
        let first = ImportHoldingsInput { source: Some("Issuer".to_string()), ..input(SPDR) };
        let summary = import_fund_holdings(&mut connection, first).unwrap();
        let expected = HoldingsSummary {
            fund: "World".to_string(),
            holdings: 2,
            total_weight: 1.0,
            with_isin: 1,
            as_of: day("2026-12-31"),
            warnings: Vec::new(),
        };
        assert_eq!(summary, expected);
        let plan = store::load(&mut connection, Day::default()).unwrap();
        assert_eq!(plan.securities[0].kind, SecurityKind::Fund);
        assert_eq!(plan.securities[0].holdings_as_of, day("2026-12-31"));
        assert_eq!(plan.securities[0].holdings_source.as_deref(), Some("Issuer"));

        // neither date nor source of the old file may stay
        let summary = import_fund_holdings(&mut connection, input("Name,Weight (%)\nA,20\nB,x\nC,5")).unwrap();
        assert_eq!((summary.holdings, summary.total_weight, summary.as_of), (2, 0.25, None));
        let warned = |text: &str| summary.warnings.iter().any(|warning| warning.contains(text));
        assert!(warned("25.0 %") && warned("2 of 2") && warned("as_of") && warned("e.g. B"), "{:?}", summary.warnings);
        let plan = store::load(&mut connection, Day::default()).unwrap();
        assert_eq!(plan.holdings.len(), 2);
        assert_eq!((plan.securities[0].holdings_as_of, &plan.securities[0].holdings_source), (None, &None));

        // a broken file changes nothing
        assert!(import_fund_holdings(&mut connection, input("nothing")).is_err());
        assert_eq!(store::load(&mut connection, Day::default()).unwrap().holdings.len(), 2);
    }

    #[test]
    fn warns_about_the_file_of_another_fund() {
        let mut connection = with_fund("fund");
        let other = SPDR.replace("IE00DEM0WLD9", "IE00DEM0TEC2").replace("99.5", "104.5");
        let given = ImportHoldingsInput { as_of: day("2026-11-30"), ..input(&other) };
        let summary = import_fund_holdings(&mut connection, given).unwrap();
        assert_eq!(summary.as_of, day("2026-11-30"));
        let [too_much, another] = &summary.warnings[..] else { panic!("{:?}", summary.warnings) };
        assert!(too_much.contains("105.0 %") && another.contains("IE00DEM0TEC2"), "{:?}", summary.warnings);
    }

    #[test]
    fn a_file_that_is_too_large_is_not_even_read() {
        let directory = std::env::temp_dir().join(format!("youfinance-holdings-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("large.csv");
        std::fs::File::create(&path).unwrap().set_len(files::MAX_FILE as u64 + 1).unwrap();
        let too_large = ImportHoldingsInput {
            path: Some(path.to_string_lossy().into_owned()),
            content_base64: None,
            ..input(SPDR)
        };
        let error = import_fund_holdings(&mut with_fund("fund"), too_large).unwrap_err();
        std::fs::remove_dir_all(&directory).unwrap();
        assert!(error.contains("too large"), "{error}");
        // neither is what is no file, a device may never end
        let directory = ImportHoldingsInput {
            path: Some(std::env::temp_dir().to_string_lossy().into_owned()),
            content_base64: None,
            ..input(SPDR)
        };
        let error = import_fund_holdings(&mut with_fund("fund"), directory).unwrap_err();
        assert!(error.contains("not a file"), "{error}");
    }

    #[test]
    fn needs_a_known_fund_and_one_file() {
        let refused = |connection: &mut SqliteConnection, input| import_fund_holdings(connection, input).unwrap_err();
        let error = refused(&mut test_connection(), input(SPDR));
        assert!(error.contains("record a position"), "{error}");
        assert!(refused(&mut with_fund("stock"), input(SPDR)).contains("stock"));
        let both = ImportHoldingsInput { path: Some("holdings.csv".to_string()), ..input(SPDR) };
        assert!(refused(&mut with_fund("fund"), both).contains("either"));
        let missing = ImportHoldingsInput {
            path: Some("no/such/file.csv".to_string()),
            content_base64: None,
            ..input(SPDR)
        };
        assert!(refused(&mut with_fund("fund"), missing).contains("no/such/file.csv"));
    }

    #[test]
    fn the_demo_file_fits_the_demo_plan() {
        let examples = concat!(env!("CARGO_MANIFEST_DIR"), "/../doc/examples");
        let mut connection = test_connection();
        run(&mut connection, "import_plan", json!({ "path": format!("{examples}/demo-plan.json") })).unwrap();
        let file = json!({ "isin": "LU00DEM0EMK5", "path": format!("{examples}/demo-fund-holdings.csv") });
        let summary = run(&mut connection, "import_fund_holdings", file).unwrap();
        let expected = json!({
            "fund": "Demo Emerging Markets Fund", "holdings": 8, "total_weight": 1.0, "with_isin": 7,
            "as_of": "2026-12-30", "warnings": []
        });
        assert_eq!(summary, expected);
    }
}
