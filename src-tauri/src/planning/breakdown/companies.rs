//! Which lines of different funds are the same company.
//!
//! The ISIN decides. Lines without one are matched by name, and rather too rarely than wrongly: one fund lists a
//! security only once, so two of its lines are two companies unless their names tell share classes apart.

use std::collections::{
    BTreeMap,
    HashMap,
    HashSet,
};

use super::names::Name;

pub struct Listing<'a> {
    /// The fund, or the security itself if held directly
    pub list: i32,
    pub isin: Option<&'a str>,
    pub name: &'a str,
    pub ticker: Option<&'a str>,
    pub sector: Option<&'a str>,
    /// false: bonds, crypto and the like may share a name with a company, so only the ISIN counts
    pub by_name: bool,
}

/// The company of each listing, as a number that only tells them apart.
pub fn companies(listings: &[Listing]) -> Vec<usize> {
    let mut matcher = Matcher::new(listings);
    matcher.join_same_isin();
    matcher.join_share_classes();
    for by in [NameMatch::Strict, NameMatch::Loose, NameMatch::CutOff] {
        matcher.join_same_name(by);
    }
    (0..listings.len()).map(|index| matcher.groups.of(index)).collect()
}

#[derive(Clone, Copy, PartialEq)]
enum NameMatch {
    Strict,
    Loose,
    /// One is the beginning of the other
    CutOff,
}

struct Matcher<'a> {
    listings: &'a [Listing<'a>],
    /// Each name once, because funds repeat them
    names: Vec<Name>,
    /// Listing to name
    name_of: Vec<usize>,
    /// What can be matched by name: one listing for each name an ISIN goes by, and all without ISIN
    with_isin: Vec<usize>,
    without_isin: Vec<usize>,
    groups: Groups,
}

impl<'a> Matcher<'a> {
    fn new(listings: &'a [Listing]) -> Self {
        let mut known = HashMap::new();
        let mut names = Vec::new();
        let mut name_of = Vec::with_capacity(listings.len());
        for listing in listings {
            name_of.push(*known.entry(listing.name).or_insert_with(|| {
                names.push(Name::of(listing.name));
                names.len() - 1
            }));
        }
        let mut seen = HashSet::new();
        let (with_isin, without_isin) = (0..listings.len())
            .filter(|index| listings[*index].by_name)
            .filter(|index| listings[*index].isin.is_none() || seen.insert((listings[*index].isin, name_of[*index])))
            .partition(|index| listings[*index].isin.is_some());
        let groups = Groups::new(listings, |index| names[name_of[index]].share_class);
        Matcher { listings, names, name_of, with_isin, without_isin, groups }
    }

    fn name(&self, index: usize) -> &Name {
        &self.names[self.name_of[index]]
    }

    fn join_same_isin(&mut self) {
        let mut first = HashMap::new();
        for (index, listing) in self.listings.iter().enumerate() {
            if let Some(isin) = listing.isin {
                self.groups.join(*first.entry(isin).or_insert(index), index);
            }
        }
    }

    fn join_share_classes(&mut self) {
        let mut same_name: HashMap<&str, Vec<usize>> = HashMap::new();
        for &index in &self.with_isin {
            let others = same_name.entry(&self.names[self.name_of[index]].strict).or_default();
            for &other in others.iter() {
                if self.are_share_classes(index, other) {
                    self.groups.join(other, index);
                }
            }
            others.push(index);
        }
    }

    /// Two ISINs of one company, given that the names are equal apart from the share class?
    fn are_share_classes(&self, index: usize, other: usize) -> bool {
        let (listing, other_listing) = (&self.listings[index], &self.listings[other]);
        let (isin, other_isin) = (listing.isin.unwrap_or_default(), other_listing.isin.unwrap_or_default());
        let (name, other_name) = (self.name(index), self.name(other));
        if isin.starts_with("US") && other_isin.starts_with("US") {
            // the next six characters are the issuer
            return isin.get(..8) == other_isin.get(..8);
        }
        if isin.get(..2) == other_isin.get(..2) {
            let same_words = listing.name.eq_ignore_ascii_case(other_listing.name);
            return same_words || name.share_class || other_name.share_class;
        }
        name.receipt || other_name.receipt
    }

    /// Find the company of each listing without ISIN, if only one comes into question.
    fn join_same_name(&mut self, by: NameMatch) {
        let name = |index: usize| &self.names[self.name_of[index]];
        let key = |index: usize| match by {
            NameMatch::Strict => name(index).strict.as_str(),
            NameMatch::Loose => name(index).loose.as_str(),
            NameMatch::CutOff => name(index).full.as_str(),
        };

        let mut known: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for &index in &self.with_isin {
            known.entry(key(index)).or_default().push(index);
        }
        for &index in &self.without_isin {
            let (listing, key) = (&self.listings[index], key(index));
            let ticker_of = |other: &usize| same_ticker(listing.ticker, self.listings[*other].ticker);
            let sector_of = |other: &usize| listing.sector.is_some() && listing.sector == self.listings[*other].sector;
            let has_class = |other: &usize| name(index).share_class || name(*other).share_class;

            let mut found: Vec<usize> = if by == NameMatch::CutOff {
                let longer = known.range(key..).take_while(|(other, _)| other.starts_with(key));
                let longer = longer.filter(|(other, _)| name(index).cut_off && is_cut_off(key, other));
                let shorter = (1..key.len()).filter_map(|end| known.get_key_value(key.get(..end)?));
                let shorter = shorter.filter(|(other, _)| is_cut_off(other, key));
                let shorter = shorter.flat_map(|(_, others)| others).filter(|other| name(**other).cut_off);
                longer.flat_map(|(_, others)| others).chain(shorter).copied().collect()
            } else {
                known.get(key).cloned().unwrap_or_default()
            };
            found.retain(|other| {
                self.groups.can_join(index, *other) && (has_class(other) || ticker_of(other) != Some(false))
            });

            // if there are several, ticker or sector may tell which one is meant
            let same_ticker = found.iter().copied().filter(|other| ticker_of(other) == Some(true)).collect();
            let same_sector = found.iter().copied().filter(sector_of).collect();
            for candidates in [found, same_ticker, same_sector] {
                if let Some(other) = self.groups.only_one(&candidates) {
                    self.groups.join(other, index);
                    break;
                }
            }
            known.entry(key).or_default().push(index);
        }
    }
}

/// Is this clearly the beginning of a longer name, and not a complete one like "Brookfield Asset Management" besides
/// "Brookfield Asset Management Reinsurance"?
fn is_cut_off(start: &str, name: &str) -> bool {
    let within_word = |rest: &str| !rest.is_empty() && !rest.starts_with(' ');
    let no_end = [" OF", " DE", " Y"].iter().any(|word| start.ends_with(word));
    name.strip_prefix(start).is_some_and(|rest| within_word(rest) || no_end)
}

/// `None` if one of them is not known. The exchange behind a ticker does not matter: "SAP GY" is "SAP".
fn same_ticker(ticker: Option<&str>, other: Option<&str>) -> Option<bool> {
    let symbol = |ticker: &str| -> String {
        let first = ticker.split_whitespace().next().unwrap_or_default();
        first.chars().filter(|character| character.is_ascii_alphanumeric()).collect()
    };
    Some(symbol(ticker?).eq_ignore_ascii_case(&symbol(other?)))
}

/// Listings that turned out to be one company.
struct Groups {
    /// Each listing points to another one of its group; the first one of a group to itself
    parent: Vec<usize>,
    has_isin: Vec<bool>,
    /// Lists in which the group has a line that is not marked as a share class
    lists: Vec<Vec<i32>>,
}

impl Groups {
    fn new(listings: &[Listing], share_class: impl Fn(usize) -> bool) -> Self {
        Groups {
            parent: (0..listings.len()).collect(),
            has_isin: listings.iter().map(|listing| listing.isin.is_some()).collect(),
            lists: listings
                .iter()
                .enumerate()
                .map(|(index, listing)| if share_class(index) { Vec::new() } else { vec![listing.list] })
                .collect(),
        }
    }

    fn of(&mut self, mut index: usize) -> usize {
        while self.parent[index] != index {
            self.parent[index] = self.parent[self.parent[index]];
            index = self.parent[index];
        }
        index
    }

    fn join(&mut self, index: usize, other: usize) {
        let (first, second) = (self.of(index), self.of(other));
        if first != second {
            self.parent[second] = first;
            self.has_isin[first] |= self.has_isin[second];
            let lists = std::mem::take(&mut self.lists[second]);
            self.lists[first].extend(lists);
        }
    }

    fn can_join(&mut self, index: usize, other: usize) -> bool {
        let (first, second) = (self.of(index), self.of(other));
        first != second
            && !(self.has_isin[first] && self.has_isin[second])
            && !self.lists[first].iter().any(|list| self.lists[second].contains(list))
    }

    /// One of the listings if all of them belong to the same group.
    fn only_one(&mut self, listings: &[usize]) -> Option<usize> {
        let first = *listings.first()?;
        let group = self.of(first);
        listings.iter().all(|listing| self.of(*listing) == group).then_some(first)
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const WORLD: i32 = 1;
    const TECH: i32 = 2;

    fn line(list: i32, isin: &'static str, name: &'static str) -> Listing<'static> {
        let isin = Some(isin).filter(|isin| !isin.is_empty());
        Listing { list, isin, name, ticker: None, sector: None, by_name: true }
    }

    /// Number the companies in the order in which they appear.
    fn grouped(listings: &[Listing]) -> Vec<usize> {
        let mut seen = Vec::new();
        companies(listings)
            .into_iter()
            .map(|company| {
                seen.iter().position(|other| *other == company).unwrap_or_else(|| {
                    seen.push(company);
                    seen.len() - 1
                })
            })
            .collect()
    }

    #[test]
    fn the_isin_decides_whatever_the_name() {
        let listings = [
            line(WORLD, "US0378331005", "Apple Inc"),
            line(TECH, "US0378331005", "Apfel"),
            line(TECH, "US5949181045", "Apple Inc"),
        ];
        assert_eq!(grouped(&listings), [0, 0, 1]);
    }

    #[test]
    fn lines_without_isin_join_by_name() {
        let listings = [
            line(WORLD, "US0378331005", "Apple Inc."),
            line(TECH, "", "APPLE INC USD0.00001"),
            line(3, "", "Munich Re"),
            line(WORLD, "", "MUNICH RE AG"),
            line(WORLD, "", "Applied Materials"),
        ];
        assert_eq!(grouped(&listings), [0, 0, 1, 1, 2]);
    }

    #[test]
    fn share_classes_are_one_company() {
        let listings = [
            line(WORLD, "US02079K3059", "Alphabet Inc. Class A"),
            line(WORLD, "US02079K1079", "Alphabet Inc. Class C"),
            line(TECH, "", "ALPHABET INC CLASS A"),
            line(TECH, "", "ALPHABET INC CLASS C"),
            line(WORLD, "DE0006048408", "Henkel AG & Co KGaA"),
            line(WORLD, "DE0006048432", "Henkel AG & Co KGaA Pref"),
            line(WORLD, "KYG875721634", "Tencent Holdings Ltd."),
            line(TECH, "US88032Q1094", "Tencent Holdings Ltd. Sponsored ADR"),
        ];
        assert_eq!(grouped(&listings), [0, 0, 0, 0, 1, 1, 2, 2]);
    }

    #[test]
    fn two_isins_with_a_similar_name_stay_apart() {
        let listings = [
            line(WORLD, "US58933Y1055", "Merck & Co. Inc."),
            line(WORLD, "DE0006599905", "Merck KGaA"),
            // the same name, but another issuer
            line(WORLD, "US1111111117", "Liberty Corp Class A"),
            line(WORLD, "US2222222224", "Liberty Corp Class C"),
            line(WORLD, "JP3732000009", "SoftBank Corp."),
            line(WORLD, "JP3436100006", "SoftBank Group Corp."),
        ];
        assert_eq!(grouped(&listings), [0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn a_name_that_fits_two_companies_joins_neither() {
        let listings = [
            line(WORLD, "US26884L1098", "EQT Corp"),
            line(WORLD, "SE0012853455", "EQT AB"),
            line(TECH, "", "EQT"),
        ];
        assert_eq!(grouped(&listings), [0, 1, 2]);

        // unless ticker or sector tell which one it is
        let [corp, ab, unknown] = listings;
        let listings = [
            Listing { ticker: Some("EQT UN"), sector: Some("Energy"), ..corp },
            Listing { ticker: Some("EQT SS"), sector: Some("Financials"), ..ab },
            Listing { sector: Some("Financials"), ..unknown },
        ];
        assert_eq!(grouped(&listings), [0, 1, 1]);
    }

    #[test]
    fn two_lines_of_one_fund_are_two_companies() {
        let listings = [line(WORLD, "", "EQT CORP"), line(WORLD, "", "EQT")];
        assert_eq!(grouped(&listings), [0, 1]);
    }

    #[test]
    fn different_tickers_speak_against_the_same_company() {
        let with_ticker = |listing, ticker| Listing { ticker: Some(ticker), ..listing };
        let listings = [
            with_ticker(line(WORLD, "US2546871060", "Delta Inc"), "DIS"),
            with_ticker(line(TECH, "", "DELTA"), "DAL"),
            with_ticker(line(3, "", "DELTA"), "DIS UN"),
        ];
        assert_eq!(grouped(&listings), [0, 1, 0]);
    }

    #[test]
    fn long_names_may_be_cut_off() {
        let listings = [
            line(WORLD, "US4595061015", "International Flavors & Fragrances Inc."),
            line(TECH, "", "INTERNATIONAL FLAVORS & FRAG"),
            line(WORLD, "KR7024110009", "Industrial Bank of Korea"),
            line(TECH, "", "INDUSTRIAL BANK"),
        ];
        assert_eq!(grouped(&listings), [0, 0, 1, 2]);
    }

    #[rstest]
    #[case("DE000ENER6Y0", "Siemens Energy AG", "Siemens Aktiengesellschaft")]
    #[case("JP3902400005", "Mitsubishi Electric Corp.", "Mitsubishi Corporation Limited")]
    #[case("CNE1000048G6", "China Railway Signal & Communication Corp.", "China Railway Group Limited")]
    #[case("US88034P1093", "Tencent Music Entertainment Group", "Tencent Holdings Limited Ord Reg")]
    #[case("US11271J1079", "Brookfield Asset Management Reinsurance", "Brookfield Asset Management")]
    fn a_long_but_complete_name_is_not_cut_off(
        #[case] isin: &'static str,
        #[case] name: &'static str,
        #[case] other: &'static str,
    ) {
        assert_eq!(grouped(&[line(WORLD, isin, name), line(TECH, "", other)]), [0, 1]);
        // whichever of them has the ISIN
        assert_eq!(grouped(&[line(WORLD, isin, other), line(TECH, "", name)]), [0, 1]);
    }

    #[rstest]
    #[case("Taiwan Semiconductor Manufacturing Co., Ltd.", "TAIWAN SEMICONDUCTOR MANUFAC")]
    #[case("Cognizant Technology Solutions Corporation Class A", "COGNIZANT TECHNOLOGY SOLUTIONS CLA")]
    // cut off within the legal form
    #[case("Washington H. Soul Pattinson and Company Limited", "WASHINGTON H SOUL PATTINSON & COMP")]
    #[case("Canadian Natural Resources Limited", "CANADIAN NATURAL RESOURCES LIMI")]
    #[case("Banca Monte dei Paschi di Siena S.p.A.", "BANCA MONTE DEI PASCHI DI SIENA SP")]
    #[case("ACS Actividades de Construccion y Servicios SA", "ACS ACTIVIDADES DE CONSTRUCCION Y")]
    #[case("Münchener Rückversicherungs-Gesellschaft AG", "MUENCHENER RUECKVERSICHERUNGS-GESE")]
    #[case("Rogers Communications Inc. Class B", "ROGERS COMMUNICATIONS NON-VOTING I")]
    fn a_name_that_was_cut_off_still_matches(#[case] name: &'static str, #[case] cut_off: &'static str) {
        assert_eq!(grouped(&[line(WORLD, "US0378331005", name), line(TECH, "", cut_off)]), [0, 0]);
        assert_eq!(grouped(&[line(WORLD, "US0378331005", cut_off), line(TECH, "", name)]), [0, 0]);
    }

    #[test]
    fn only_companies_are_matched_by_name() {
        let listings = [
            line(WORLD, "US0378331005", "Apple Inc"),
            Listing { by_name: false, ..line(TECH, "", "Apple Inc") },
        ];
        assert_eq!(grouped(&listings), [0, 1]);
        assert!(companies(&[]).is_empty());
    }
}
