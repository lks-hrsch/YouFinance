//! What the portfolio really consists of.

mod companies;
mod names;

use std::{
    cmp::Reverse,
    collections::HashMap,
};

use self::{
    companies::{
        companies,
        Listing,
    },
    names::{
        fold,
        readable,
        without_share_class,
    },
};
use super::{
    holdings::labels,
    inputs::*,
    model::*,
    plan::*,
    store::Result,
    types::*,
    views::*,
};

const DEFAULT_LIMIT: i32 = 50;
const MAX_LIMIT: i32 = 5000;

const CASH_IN_FUNDS: &str = "Cash and derivatives in funds";
const NOT_BROKEN_DOWN: &str = "Not broken down";
const UNKNOWN: &str = "Unknown";

/// A security with what it is worth over all accounts.
struct Held<'a> {
    security: &'a Row<Security>,
    value: Money,
    /// Of a fund, if they were imported
    holdings: Vec<&'a Holding>,
}

/// A part of the portfolio: a security held directly, one line of a fund, or what is not known of a fund.
struct Piece<'a> {
    held: &'a Held<'a>,
    amount: Money,
    /// In the fund
    weight: Option<f64>,
    content: Option<Content<'a>>,
}

#[derive(Clone, Copy, Default)]
struct Content<'a> {
    isin: Option<&'a str>,
    name: &'a str,
    ticker: Option<&'a str>,
    country: Option<&'a str>,
    sector: Option<&'a str>,
    asset_class: Option<&'a str>,
}

/// What belongs into one row.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Key<'a> {
    Company(usize),
    Label(&'a str),
    /// What is not known of a fund
    Unresolved(i32),
    /// As bought
    Security(i32),
}

/// A row before it is written out.
struct Group<'a> {
    key: Key<'a>,
    amount: Money,
    pieces: Vec<&'a Piece<'a>>,
}

pub fn breakdown(plan: &Plan, input: BreakdownInput) -> Result<BreakdownView> {
    let account = input.account.as_deref().map(|name| account_with_positions(plan, name)).transpose()?;
    let held = held(plan, account);
    let total = held.iter().map(|held| held.value).sum();
    let pieces: Vec<Piece> = held.iter().flat_map(pieces).collect();

    // securities as bought need no companies
    let companies = if input.by == BreakdownBy::Fund { vec![0; pieces.len()] } else { company_of_each(&pieces) };
    let attributes = attributes(&pieces, &companies);
    let mut groups = groups(&pieces, |index| key(&pieces[index], companies[index], &attributes, input.by));
    groups.sort_by_key(|group| Reverse(group.amount));
    let row_count = groups.len() as i32;

    if let Some(search) = input.search.as_deref().map(str::trim).filter(|search| !search.is_empty()) {
        let search = Search { lower: search.to_lowercase(), folded: fold(search) };
        groups.retain(|group| search.finds(group));
    }
    let found_total = groups.iter().map(|group| group.amount).sum();
    let limit = input.limit.unwrap_or(DEFAULT_LIMIT).clamp(0, MAX_LIMIT) as usize;
    let funds = coverage(&held, &pieces);
    Ok(BreakdownView {
        by: input.by,
        total,
        unresolved: funds.iter().map(|fund| fund.unresolved).sum(),
        row_count,
        found_count: groups.len() as i32,
        found_total,
        rows: groups.iter().take(limit).map(|group| row(group, &attributes, total)).collect(),
        rest: groups.iter().skip(limit).map(|group| group.amount).sum(),
        funds,
    })
}

fn share(amount: Money, total: Money) -> f64 {
    amount.share_of(total).unwrap_or_default()
}

/// Positions in joint accounts are not mine.
fn my_positions(plan: &Plan) -> impl Iterator<Item = (&Row<Position>, &Row<Account>, &Row<Security>)> {
    let accounts: HashMap<i32, _> = plan.accounts.iter().map(|account| (account.id, account)).collect();
    let securities: HashMap<i32, _> = plan.securities.iter().map(|security| (security.id, security)).collect();
    plan.positions.iter().filter_map(move |position| {
        let account = accounts.get(&position.account_id).filter(|account| !account.shared)?;
        Some((position, *account, *securities.get(&position.security_id)?))
    })
}

fn account_with_positions(plan: &Plan, name: &str) -> Result<i32> {
    let mut names: Vec<&str> = Vec::new();
    for (_, account, _) in my_positions(plan) {
        if same_name(&account.name, name) {
            return Ok(account.id);
        }
        if !names.contains(&account.name.as_str()) {
            names.push(&account.name);
        }
    }
    Err(format!("there is no account '{name}' with positions of mine, only: {}", names.join(", ")))
}

fn held(plan: &Plan, account: Option<i32>) -> Vec<Held<'_>> {
    let mut all: Vec<Held> = Vec::new();
    let mut index = HashMap::new();
    for (position, _, security) in my_positions(plan) {
        if account.is_some_and(|account| account != position.account_id) {
            continue;
        }
        let at = *index.entry(security.id).or_insert_with(|| {
            all.push(Held { security, value: Money::ZERO, holdings: Vec::new() });
            all.len() - 1
        });
        all[at].value += position.value;
    }
    for FundHolding { security_id, holding } in &plan.holdings {
        if let Some(held) = index.get(security_id).map(|at| &mut all[*at]) {
            if held.security.kind == SecurityKind::Fund {
                held.holdings.push(holding);
            }
        }
    }
    all
}

fn pieces<'a>(held: &'a Held<'a>) -> Vec<Piece<'a>> {
    if held.security.kind != SecurityKind::Fund {
        let content = Some(Content::of_security(held.security));
        return vec![Piece { held, amount: held.value, weight: None, content }];
    }
    let (mut weights, unknown) = weights(held);
    weights.push(unknown);
    let contents = held.holdings.iter().map(|holding| Some(Content::of_holding(holding))).chain([None]);
    split(held.value, &weights)
        .into_iter()
        .zip(weights)
        .zip(contents)
        .map(|((amount, weight), content)| Piece { held, amount, weight: Some(weight), content })
        .collect()
}

/// Share of each holding and of what is missing; together exactly 1. Rounded weights that add up to more than 1 are
/// scaled down.
fn weights(held: &Held) -> (Vec<f64>, f64) {
    let sum: f64 = held.holdings.iter().map(|holding| holding.weight).sum();
    let missing = 1.0 - sum;
    if missing > 1e-5 {
        return (held.holdings.iter().map(|holding| holding.weight).collect(), missing);
    }
    (held.holdings.iter().map(|holding| holding.weight / sum).collect(), 0.0)
}

/// Split an amount by weights that add up to 1, so that the parts add up to the amount: round down, then give the
/// missing cents to those that lost most.
fn split(amount: Money, weights: &[f64]) -> Vec<Money> {
    let exact: Vec<f64> = weights.iter().map(|weight| amount.cents() * weight).collect();
    let mut parts: Vec<Money> = exact.iter().map(|cents| Money(cents.floor() as i64)).collect();
    let missing = amount - parts.iter().copied().sum();
    let mut order: Vec<usize> = (0..parts.len()).collect();
    let lost = |index: &usize| exact[*index] - exact[*index].floor();
    order.sort_by(|a, b| lost(b).total_cmp(&lost(a)));
    for index in order.into_iter().take(missing.0.max(0) as usize) {
        parts[index] += Money(1);
    }
    parts
}

impl<'a> Content<'a> {
    fn of_security(security: &'a Security) -> Self {
        Content {
            isin: security.isin.as_deref(),
            name: &security.name,
            ticker: None,
            country: security.country.as_deref().and_then(labels::country),
            sector: security.sector.as_deref().and_then(labels::sector),
            asset_class: match security.kind {
                SecurityKind::Stock => Some("Equity"),
                SecurityKind::Bond => Some("Bond"),
                SecurityKind::MoneyMarket => Some("Money market"),
                SecurityKind::Commodity => Some("Commodity"),
                SecurityKind::Crypto => Some("Crypto"),
                SecurityKind::Cash => Some("Cash"),
                SecurityKind::Fund | SecurityKind::Other => None,
            },
        }
    }

    fn of_holding(holding: &'a Holding) -> Self {
        let sector = holding.sector.as_deref().and_then(labels::sector);
        let named = holding.asset_class.as_deref().and_then(labels::asset_class);
        Content {
            isin: holding.isin.as_deref(),
            name: &holding.name,
            ticker: holding.ticker.as_deref(),
            country: holding.country.as_deref().and_then(labels::country),
            sector,
            asset_class: named.or(match sector {
                Some(labels::CASH_AND_DERIVATIVES) => Some("Cash"),
                Some(sector) if labels::is_company_sector(sector) => Some("Equity"),
                None if holding.isin.is_none() && is_currency(&holding.name) => Some("Cash"),
                _ => None,
            }),
        }
    }

    fn is_cash_or_derivative(&self) -> bool {
        matches!(self.asset_class, Some("Cash" | "Money market" | "Derivatives"))
    }

    /// Gold and the like have neither country nor sector; they stay together under their kind.
    fn kind_without_company(&self) -> Option<&'static str> {
        match self.asset_class? {
            "Commodity" => Some("Gold and commodities"),
            "Crypto" => Some("Crypto"),
            "Cash" | "Money market" => Some("Cash and money market"),
            _ => None,
        }
    }
}

/// Some funds list their cash by the name of the currency and say nothing else about it.
fn is_currency(name: &str) -> bool {
    const CURRENCIES: [&str; 15] = [
        "CASH", "CURRENCY", "DOLLAR", "EURO", "POUND", "POUNDS", "STERLING", "YEN", "FRANC", "KRONA", "KRONE", "SHEKEL",
        "YUAN", "RUPEE", "WON",
    ];
    fold(name).split(' ').next_back().is_some_and(|word| CURRENCIES.contains(&word))
}

/// The row a piece belongs to.
fn key<'a>(piece: &Piece<'a>, company: usize, attributes: &[Content<'a>], by: BreakdownBy) -> Key<'a> {
    let id = piece.held.security.id;
    if by == BreakdownBy::Fund {
        return Key::Security(id);
    }
    let Some(content) = piece.content else {
        return if by == BreakdownBy::Company { Key::Unresolved(id) } else { Key::Label(NOT_BROKEN_DOWN) };
    };
    let known = attributes[company];
    if by == BreakdownBy::AssetClass {
        return Key::Label(content.asset_class.or(known.asset_class).unwrap_or(UNKNOWN));
    }
    if piece.weight.is_some() && content.is_cash_or_derivative() {
        return Key::Label(CASH_IN_FUNDS);
    }
    let attribute = match by {
        BreakdownBy::Country => known.country,
        BreakdownBy::Sector => known.sector,
        _ => return Key::Company(company),
    };
    Key::Label(content.kind_without_company().or(attribute).unwrap_or(UNKNOWN))
}

fn groups<'a>(pieces: &'a [Piece<'a>], key: impl Fn(usize) -> Key<'a>) -> Vec<Group<'a>> {
    let mut groups: Vec<Group> = Vec::new();
    let mut at = HashMap::new();
    for (index, piece) in pieces.iter().enumerate() {
        let key = key(index);
        let group = *at.entry(key).or_insert_with(|| {
            groups.push(Group { key, amount: Money::ZERO, pieces: Vec::new() });
            groups.len() - 1
        });
        groups[group].amount += piece.amount;
        groups[group].pieces.push(piece);
    }
    groups.retain(|group| group.amount != Money::ZERO);
    for group in &mut groups {
        group.pieces.sort_by_key(|piece| Reverse(piece.amount));
    }
    groups
}

impl<'a> Group<'a> {
    fn contents(&self) -> impl Iterator<Item = Content<'a>> + '_ {
        self.pieces.iter().filter_map(|piece| piece.content)
    }

    fn name(&self) -> String {
        let Held { security, holdings, .. } = self.pieces[0].held;
        match self.key {
            Key::Company(_) => company_name(self.contents()),
            Key::Label(label) => label.to_string(),
            Key::Unresolved(_) if holdings.is_empty() => format!("{} (holdings not imported)", security.name),
            Key::Unresolved(_) => format!("Other holdings of {}", security.name),
            Key::Security(_) => security.name.clone(),
        }
    }
}

fn row(group: &Group, attributes: &[Content], total: Money) -> BreakdownRow {
    let known = match group.key {
        Key::Company(company) => Content {
            isin: group.contents().find_map(|content| content.isin),
            ticker: group.contents().find_map(|content| content.ticker),
            ..attributes[company]
        },
        Key::Security(_) => Content::of_security(group.pieces[0].held.security),
        Key::Label(_) | Key::Unresolved(_) => Content::default(),
    };
    let text = |text: Option<&str>| text.map(str::to_string);
    let name = group.name();
    BreakdownRow {
        isin: text(known.isin),
        ticker: text(known.ticker),
        country: text(known.country),
        sector: text(known.sector),
        amount: group.amount,
        share: share(group.amount, total),
        unresolved: !matches!(group.key, Key::Security(_)) && group.contents().next().is_none(),
        sources: sources(group, &name),
        name,
    }
}

fn company_of_each(pieces: &[Piece]) -> Vec<usize> {
    let listings: Vec<Listing> = pieces
        .iter()
        .map(|piece| {
            let content = piece.content.unwrap_or_default();
            Listing {
                list: piece.held.security.id,
                isin: content.isin,
                name: content.name,
                ticker: content.ticker,
                sector: content.sector,
                by_name: piece.content.is_some() && matches!(content.asset_class, None | Some("Equity")),
            }
        })
        .collect();
    companies(&listings)
}

/// What is known about each company from any of its lines: one fund may say what another leaves out. What I entered
/// myself comes first, then the largest line.
fn attributes<'a>(pieces: &[Piece<'a>], companies: &[usize]) -> Vec<Content<'a>> {
    let mut order: Vec<usize> = (0..pieces.len()).collect();
    order.sort_by_key(|index| (pieces[*index].weight.is_some(), Reverse(pieces[*index].amount)));
    let mut all = vec![Content::default(); pieces.len()];
    for index in &order {
        let Some(content) = pieces[*index].content else { continue };
        let known = &mut all[companies[*index]];
        known.country = known.country.or(content.country);
        known.sector = known.sector.or(content.sector);
        known.asset_class = known.asset_class.or(content.asset_class);
    }
    for index in order {
        // last resort, and only for companies: the ISIN of a gold fund says where the fund is
        if let Some(content) = pieces[index].content.filter(|content| content.kind_without_company().is_none()) {
            let known = &mut all[companies[index]];
            known.country = known.country.or_else(|| labels::country_of_isin(content.isin?));
        }
    }
    all
}

/// The name of the largest line, but rather one that is not all in capitals.
fn company_name<'a>(contents: impl Iterator<Item = Content<'a>>) -> String {
    let in_capitals = |content: &Content| !content.name.chars().any(char::is_lowercase);
    let name = contents.min_by_key(in_capitals).map_or("", |content| content.name);
    readable(without_share_class(name))
}

/// Where the money in a row comes from. For a company each of its share classes is a source of its own.
fn sources(group: &Group, name: &str) -> Vec<BreakdownSource> {
    let is_company = matches!(group.key, Key::Company(_));
    let mut sources: Vec<BreakdownSource> = Vec::new();
    let mut at = HashMap::new();
    for piece in &group.pieces {
        let security = piece.held.security;
        let weight = piece.weight.filter(|_| !matches!(group.key, Key::Security(_)));
        let line = piece.content.filter(|_| is_company);
        let source = *at.entry((security.id, line.map(|line| line.isin.unwrap_or(line.name)))).or_insert_with(|| {
            let listed_as = line.filter(|_| weight.is_some()).map(|line| readable(line.name));
            sources.push(BreakdownSource {
                name: security.name.clone(),
                isin: security.isin.clone(),
                direct: weight.is_none(),
                amount: Money::ZERO,
                weight: None,
                listed_as: listed_as.filter(|listed_as| listed_as != name),
            });
            sources.len() - 1
        });
        let source = &mut sources[source];
        source.amount += piece.amount;
        source.weight = weight.map(|weight| source.weight.unwrap_or_default() + weight);
    }
    sources.retain(|source| source.amount != Money::ZERO);
    sources.sort_by_key(|source| Reverse(source.amount));
    for source in &mut sources {
        source.weight = source.weight.map(round_share);
    }
    sources
}

struct Search {
    lower: String,
    folded: String,
}

impl Search {
    fn finds(&self, group: &Group) -> bool {
        match group.key {
            // also under every name and share class a fund lists it with
            Key::Company(_) => group
                .contents()
                .any(|content| self.in_name(content.name) || self.in_code(content.isin) || self.in_code(content.ticker)),
            Key::Security(_) => {
                let security = group.pieces[0].held.security;
                self.in_name(&security.name) || self.in_code(security.isin.as_deref())
            }
            Key::Label(_) | Key::Unresolved(_) => self.in_name(&group.name()),
        }
    }

    fn in_name(&self, name: &str) -> bool {
        name.to_lowercase().contains(&self.lower) || (!self.folded.is_empty() && fold(name).contains(&self.folded))
    }

    fn in_code(&self, code: Option<&str>) -> bool {
        code.is_some_and(|code| code.to_lowercase().contains(&self.lower))
    }
}

fn coverage(held: &[Held], pieces: &[Piece]) -> Vec<FundCoverage> {
    let mut unresolved: HashMap<i32, Money> = HashMap::new();
    for piece in pieces.iter().filter(|piece| piece.content.is_none()) {
        unresolved.insert(piece.held.security.id, piece.amount);
    }
    let mut funds: Vec<FundCoverage> = held
        .iter()
        .filter(|held| held.security.kind == SecurityKind::Fund)
        .map(|held| FundCoverage {
            name: held.security.name.clone(),
            isin: held.security.isin.clone(),
            value: held.value,
            holdings: held.holdings.len() as i32,
            covered: round_share((1.0 - weights(held).1).clamp(0.0, 1.0)),
            unresolved: unresolved.get(&held.security.id).copied().unwrap_or_default(),
            holdings_as_of: held.security.holdings_as_of,
            holdings_source: held.security.holdings_source.clone(),
        })
        .collect();
    funds.sort_by_key(|fund| Reverse(fund.value));
    funds
}

pub fn positions(plan: &Plan) -> PositionsView {
    let mine: Vec<_> = my_positions(plan).collect();
    let total: Money = mine.iter().map(|(position, ..)| position.value).sum();
    let mut positions: Vec<PositionView> = mine
        .iter()
        .map(|(position, account, security)| PositionView {
            id: position.id,
            account: account.name.clone(),
            name: security.name.clone(),
            isin: security.isin.clone(),
            kind: security.kind,
            quantity: position.quantity,
            value: position.value,
            share: share(position.value, total),
            as_of: position.as_of,
            emergency_fund: position.emergency_fund,
            holdings_as_of: security.holdings_as_of,
        })
        .collect();
    positions.sort_by_key(|position| Reverse(position.value));
    PositionsView {
        total,
        by_kind: slices(total, positions.iter().map(|position| (kind_label(position.kind), position.value))),
        by_account: slices(total, positions.iter().map(|position| (position.account.as_str(), position.value))),
        positions,
    }
}

/// Sums per label, largest first.
fn slices<'a>(total: Money, amounts: impl Iterator<Item = (&'a str, Money)>) -> Vec<Slice> {
    let mut slices: Vec<Slice> = Vec::new();
    for (label, amount) in amounts {
        match slices.iter_mut().find(|slice| slice.label == label) {
            Some(slice) => slice.amount += amount,
            None => slices.push(Slice { label: label.to_string(), amount, share: None }),
        }
    }
    slices.sort_by_key(|slice| Reverse(slice.amount));
    for slice in &mut slices {
        slice.share = slice.amount.share_of(total);
    }
    slices
}

fn kind_label(kind: SecurityKind) -> &'static str {
    match kind {
        SecurityKind::Stock => "Stocks",
        SecurityKind::Fund => "Funds",
        SecurityKind::Bond => "Bonds",
        SecurityKind::MoneyMarket => "Money market",
        SecurityKind::Commodity => "Gold and commodities",
        SecurityKind::Crypto => "Crypto",
        SecurityKind::Cash => "Cash",
        SecurityKind::Other => "Other",
    }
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

    const WORLD: i32 = 1;
    const TECH: i32 = 2;
    const APPLE: i32 = 3;

    fn euros(amount: f64) -> Money {
        Money::from_euros(amount)
    }

    fn security(id: i32, kind: SecurityKind, name: &str, isin: Option<&str>) -> Row<Security> {
        Row::from((id, Security { isin: isin.map(str::to_string), name: name.to_string(), kind, ..Default::default() }))
    }

    fn position(account_id: i32, security_id: i32, value: f64) -> Row<Position> {
        let id = account_id * 100 + security_id;
        Row::from((id, Position { account_id, security_id, value: euros(value), ..Default::default() }))
    }

    fn account(id: i32, name: &str) -> Row<Account> {
        Row::from((id, Account { name: name.to_string(), kind: AccountKind::Depot, ..Default::default() }))
    }

    fn holding(security_id: i32, isin: &str, name: &str, weight: f64) -> FundHolding {
        let isin = Some(isin.to_string()).filter(|isin| !isin.is_empty());
        FundHolding { security_id, holding: Holding { isin, name: name.to_string(), weight, ..Default::default() } }
    }

    fn cash(security_id: i32, name: &str, weight: f64) -> FundHolding {
        let mut cash = holding(security_id, "", name, weight);
        cash.holding.asset_class = Some("Cash".to_string());
        cash
    }

    /// 1000 € in a complete fund, 500 € in one with only its largest holding, and 300 € of Apple.
    fn plan() -> Plan {
        Plan {
            accounts: vec![account(1, "Depot"), account(2, "Broker")],
            securities: vec![
                security(WORLD, SecurityKind::Fund, "World Fund", Some("IE00DEM0WLD9")),
                security(TECH, SecurityKind::Fund, "Tech Fund", Some("IE00DEM0TEC2")),
                security(APPLE, SecurityKind::Stock, "Apple", Some("US0378331005")),
            ],
            positions: vec![position(1, WORLD, 1000.0), position(2, TECH, 500.0), position(1, APPLE, 300.0)],
            holdings: vec![
                holding(WORLD, "US0378331005", "APPLE INC", 0.5),
                holding(WORLD, "DE0007164600", "SAP SE", 0.3),
                holding(WORLD, "US02079K3059", "Alphabet Inc. Class A", 0.12),
                holding(WORLD, "US02079K1079", "Alphabet Inc. Class C", 0.08),
                holding(TECH, "", "APPLE INC USD0.00001", 0.4),
            ],
            ..Default::default()
        }
    }

    fn by(by: BreakdownBy) -> BreakdownInput {
        BreakdownInput { by, ..Default::default() }
    }

    fn rows(view: &BreakdownView) -> Vec<(&str, f64)> {
        view.rows.iter().map(|row| (row.name.as_str(), row.amount.cents() / 100.0)).collect()
    }

    fn assert_adds_up(view: &BreakdownView) {
        assert_eq!(view.rows.iter().map(|row| row.amount).sum::<Money>() + view.rest, view.total);
        for row in &view.rows {
            assert_eq!(row.sources.iter().map(|source| source.amount).sum::<Money>(), row.amount, "{}", row.name);
        }
    }

    #[test]
    fn a_company_collects_its_money_from_everywhere() {
        let view = breakdown(&plan(), by(BreakdownBy::Company)).unwrap();
        // Apple: 300 directly, 1000 * 50 %, 500 * 40 %
        let expected =
            [("Apple", 1000.0), ("Other holdings of Tech Fund", 300.0), ("SAP SE", 300.0), ("Alphabet Inc.", 200.0)];
        let mut found = rows(&view);
        found.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
        assert_eq!(found, expected);
        assert_eq!((view.total, view.unresolved, view.row_count), (euros(1800.0), euros(300.0), 4));
        assert_adds_up(&view);

        let apple = &view.rows[0];
        assert_eq!((apple.isin.as_deref(), apple.share), (Some("US0378331005"), 0.555556));
        let sources: Vec<_> = apple.sources.iter().map(|s| (s.name.as_str(), s.direct, s.amount, s.weight)).collect();
        let expected = [
            ("World Fund", false, euros(500.0), Some(0.5)),
            ("Apple", true, euros(300.0), None),
            ("Tech Fund", false, euros(200.0), Some(0.4)),
        ];
        assert_eq!(sources, expected);

        // both share classes stay visible
        let alphabet = view.rows.iter().find(|row| row.name == "Alphabet Inc.").unwrap();
        let listed: Vec<_> = alphabet.sources.iter().map(|s| (s.listed_as.as_deref().unwrap(), s.amount)).collect();
        assert_eq!(listed, [("Alphabet Inc. Class A", euros(120.0)), ("Alphabet Inc. Class C", euros(80.0))]);

        let unresolved = view.rows.iter().find(|row| row.unresolved).unwrap();
        assert_eq!((unresolved.name.as_str(), unresolved.amount), ("Other holdings of Tech Fund", euros(300.0)));
    }

    #[test]
    fn no_cent_is_lost_or_made_up() {
        for cents in [0, 1, 2, 7, 100, 9_999, 123_457, -5, -12_345] {
            for weights in [vec![1.0], vec![1.0 / 3.0; 3], vec![0.7, 0.55, -0.25], vec![1.0 / 7.0; 7], vec![0.1; 10]] {
                let parts = split(Money(cents), &weights);
                assert_eq!(parts.iter().copied().sum::<Money>(), Money(cents), "{cents} by {weights:?}");
                for (part, weight) in parts.iter().zip(&weights) {
                    assert!((part.cents() - cents as f64 * weight).abs() < 1.0, "{cents} by {weights:?}: {parts:?}");
                }
            }
        }
        // the cents go to those that lost most by rounding down: 33.4, 33.3, 33.3
        assert_eq!(split(Money(100), &[0.333, 0.333, 0.334]), [Money(33), Money(33), Money(34)]);
    }

    #[test]
    fn weights_above_one_are_scaled_down() {
        let mut plan = plan();
        plan.positions = vec![position(1, WORLD, 1000.0)];
        plan.holdings = vec![holding(WORLD, "", "A", 0.75), holding(WORLD, "", "B", 0.5)];
        let view = breakdown(&plan, by(BreakdownBy::Company)).unwrap();
        assert_eq!(rows(&view), [("A", 600.0), ("B", 400.0)]);
        assert_eq!((view.unresolved, view.funds[0].covered), (Money::ZERO, 1.0));
        assert_eq!(view.rows[0].sources[0].weight, Some(0.6));
    }

    #[test]
    fn debt_and_futures_do_not_break_the_sum() {
        let mut plan = plan();
        plan.securities.push(security(4, SecurityKind::Cash, "Margin loan", None));
        plan.positions = vec![position(1, WORLD, 1000.01), position(1, 4, -200.0)];
        plan.holdings = vec![
            holding(WORLD, "US0378331005", "Apple", 1.02),
            cash(WORLD, "USD CASH", 0.01),
            cash(WORLD, "EUR CASH", -0.03),
        ];
        let view = breakdown(&plan, by(BreakdownBy::Company)).unwrap();
        // one row for all currencies, -2 % of 1000.01 = -20.0002
        assert_eq!(rows(&view), [("Apple", 1020.01), (CASH_IN_FUNDS, -20.0), ("Margin loan", -200.0)]);
        assert_eq!(view.total, euros(800.01));
        assert_adds_up(&view);
        assert_eq!(view.rows[1].sources[0].weight, Some(-0.02));
    }

    #[test]
    fn a_fund_without_holdings_stays_whole() {
        let mut plan = plan();
        plan.holdings.clear();
        let view = breakdown(&plan, by(BreakdownBy::Company)).unwrap();
        let expected = [
            ("World Fund (holdings not imported)", 1000.0),
            ("Tech Fund (holdings not imported)", 500.0),
            ("Apple", 300.0),
        ];
        assert_eq!(rows(&view), expected);
        assert_eq!(view.unresolved, euros(1500.0));
        assert_eq!(view.funds.iter().map(|fund| fund.covered).collect::<Vec<_>>(), [0.0, 0.0]);

        let view = breakdown(&plan, by(BreakdownBy::Sector)).unwrap();
        assert_eq!(rows(&view), [(NOT_BROKEN_DOWN, 1500.0), (UNKNOWN, 300.0)]);
        assert!(view.rows[0].unresolved && !view.rows[1].unresolved);
    }

    #[test]
    fn companies_worth_less_than_a_cent_are_left_out() {
        let mut plan = plan();
        plan.positions = vec![position(1, WORLD, 1.0)];
        plan.holdings = vec![holding(WORLD, "", "Big", 0.999), holding(WORLD, "", "Tiny", 0.001)];
        let view = breakdown(&plan, by(BreakdownBy::Company)).unwrap();
        assert_eq!(rows(&view), [("Big", 1.0)]);
        assert_eq!(view.row_count, 1);
    }

    #[test]
    fn one_account_or_all_that_are_mine() {
        let mut plan = plan();
        plan.accounts.push(account(3, "Joint"));
        plan.accounts[2].data.shared = true;
        plan.positions.push(position(3, APPLE, 5000.0));
        plan.positions.push(position(2, WORLD, 10.0));
        let of = |name: &str| BreakdownInput { account: Some(name.to_string()), ..Default::default() };
        assert_eq!(breakdown(&plan, BreakdownInput::default()).unwrap().total, euros(1810.0));
        assert_eq!(breakdown(&plan, of("broker")).unwrap().total, euros(510.0));
        for name in ["Joint", "Elsewhere"] {
            let error = breakdown(&plan, of(name)).unwrap_err();
            assert!(error.ends_with("only: Depot, Broker"), "{error}");
        }

        // the same fund at two brokers is one source
        let view = breakdown(&plan, by(BreakdownBy::Fund)).unwrap();
        assert_eq!(rows(&view), [("World Fund", 1010.0), ("Tech Fund", 500.0), ("Apple", 300.0)]);
        assert_eq!(view.rows[0].sources.len(), 1);
        assert_adds_up(&view);
        assert_eq!(positions(&plan).total, euros(1810.0));
    }

    #[rstest]
    #[case("apple", &["Apple"])]
    #[case("US02079K1079", &["Alphabet Inc."])]
    #[case("class c", &["Alphabet Inc."])]
    #[case("SAP-SE", &["SAP SE"])]
    #[case("other holdings", &["Other holdings of Tech Fund"])]
    #[case("nothing", &[])]
    #[case("  ", &["Apple", "SAP SE", "Other holdings of Tech Fund", "Alphabet Inc."])]
    fn search_finds_names_and_codes(#[case] search: &str, #[case] expected: &[&str]) {
        let input = BreakdownInput { search: Some(search.to_string()), ..Default::default() };
        let view = breakdown(&plan(), input).unwrap();
        assert_eq!(rows(&view).iter().map(|row| row.0).collect::<Vec<_>>(), expected);
        assert_eq!((view.row_count, view.total, view.rest), (4, euros(1800.0), Money::ZERO));
    }

    #[test]
    fn the_limit_says_what_it_cuts_off() {
        let limited = |limit, search: Option<&str>| {
            let input = BreakdownInput { limit: Some(limit), search: search.map(str::to_string), ..Default::default() };
            let view = breakdown(&plan(), input).unwrap();
            assert_eq!(view.row_count, 4);
            (view.rows.len(), view.rest, view.found_count, view.found_total)
        };
        assert_eq!(limited(1, None), (1, euros(800.0), 4, euros(1800.0)));
        assert_eq!(limited(0, None), (0, euros(1800.0), 4, euros(1800.0)));
        assert_eq!(limited(-3, None), (0, euros(1800.0), 4, euros(1800.0)));
        // "ap" is in Apple and SAP
        assert_eq!(limited(1, Some("ap")), (1, euros(300.0), 2, euros(1300.0)));
        assert_eq!(limited(5, Some("nothing")), (0, Money::ZERO, 0, Money::ZERO));
    }

    #[test]
    fn countries_and_sectors_come_from_whoever_knows_them() {
        let mut plan = plan();
        plan.securities.push(security(4, SecurityKind::Commodity, "Gold", Some("DE00DEM0GLD7")));
        plan.positions.push(position(1, 4, 50.0));
        plan.holdings[0].holding.sector = Some("Informationstechnologie".to_string());
        plan.holdings[1].holding.country = Some("DE".to_string());
        plan.holdings.push(holding(TECH, "IE00B4BNMY34", "Accenture", 0.1));
        plan.holdings.push(cash(TECH, "USD CASH", 0.1));

        let view = breakdown(&plan, by(BreakdownBy::Country)).unwrap();
        // Apple and Alphabet by their ISIN; an Irish ISIN proves nothing
        let expected = [
            ("United States", 1200.0),
            ("Germany", 300.0),
            (NOT_BROKEN_DOWN, 200.0),
            (UNKNOWN, 50.0),
            (CASH_IN_FUNDS, 50.0),
            ("Gold and commodities", 50.0),
        ];
        let mut found = rows(&view);
        found[3..].sort_by_key(|row| expected.iter().position(|other| other == row));
        assert_eq!(found, expected);
        assert_adds_up(&view);

        // what one fund says about Apple holds for all of Apple
        let view = breakdown(&plan, by(BreakdownBy::Sector)).unwrap();
        assert_eq!(rows(&view)[0], ("Information Technology", 1000.0));
        let sources: Vec<_> = view.rows[0].sources.iter().map(|source| (source.name.as_str(), source.direct)).collect();
        assert_eq!(sources, [("World Fund", false), ("Apple", true), ("Tech Fund", false)]);

        let view = breakdown(&plan, by(BreakdownBy::AssetClass)).unwrap();
        let of = |name: &str| rows(&view).iter().find(|row| row.0 == name).map(|row| row.1);
        assert_eq!((of("Equity"), of("Commodity"), of("Cash")), (Some(1000.0), Some(50.0), Some(50.0)));
        assert_adds_up(&view);
    }

    #[test]
    fn an_empty_plan_is_an_empty_breakdown() {
        for by in
            [BreakdownBy::Company, BreakdownBy::Country, BreakdownBy::Sector, BreakdownBy::AssetClass, BreakdownBy::Fund]
        {
            let view = breakdown(&Plan::default(), BreakdownInput { by, ..Default::default() }).unwrap();
            assert_eq!((view.total, view.rows.len(), view.funds.len()), (Money::ZERO, 0, 0));
        }
        assert!(positions(&Plan::default()).positions.is_empty());
    }

    #[test]
    fn positions_are_summed_by_kind_and_account() {
        let view = positions(&plan());
        let slices = |slices: &[Slice]| -> Vec<(String, Money)> {
            slices.iter().map(|slice| (slice.label.clone(), slice.amount)).collect()
        };
        assert_eq!(slices(&view.by_kind), [("Funds".into(), euros(1500.0)), ("Stocks".into(), euros(300.0))]);
        assert_eq!(slices(&view.by_account), [("Depot".into(), euros(1300.0)), ("Broker".into(), euros(500.0))]);
        assert_eq!(view.positions[0].name, "World Fund");
        assert_eq!(view.positions[2].share, 0.166667);
    }

    #[test]
    fn the_demo_plan_to_the_cent() {
        let mut connection = test_connection();
        let demo: serde_json::Value =
            serde_json::from_str(include_str!("../../../doc/examples/demo-plan.json")).unwrap();
        run(&mut connection, "import_plan", json!({ "plan": demo })).unwrap();
        let plan = store::load(&mut connection, Day::default()).unwrap();
        let input = BreakdownInput { limit: Some(5000), ..Default::default() };
        let view = breakdown(&plan, input).unwrap();
        assert_eq!(view.total, euros(24_705.05));
        // 36.75 % of 3180.90 (top 5 only) and all of 1204.05 (not imported)
        assert_eq!(view.unresolved, euros(1_168.98 + 1_204.05));
        // 1611.60 directly + 9.5 % of 14630.27 + 18.5 % of 3180.90
        assert_eq!((view.rows[0].name.as_str(), view.rows[0].amount), ("Apple Inc", euros(3_589.94)));
        assert_adds_up(&view);
    }
}
