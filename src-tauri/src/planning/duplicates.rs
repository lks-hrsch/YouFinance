//! Whether two transactions of the same day and amount are one payment that was read twice, maybe from two sources.
//! Banks write the same payment in many ways, and an agent that reads a PDF in yet another one.

use std::collections::{
    HashMap,
    HashSet,
};

use super::{
    bookings::Booking,
    names::*,
};

/// Kinds of bookings and what stands around the purpose. Every second payment has them, so they tell nothing about one.
const GENERIC: [&str; 95] = [
    "abbuchung",
    "am",
    "an",
    "and",
    "at",
    "atm",
    "auszahlung",
    "basislastschrift",
    "bei",
    "bestellnummer",
    "bestellung",
    "bic",
    "booking",
    "buchung",
    "card",
    "cash",
    "cred",
    "credit",
    "dauerauftrag",
    "debit",
    "debitk",
    "debitkarte",
    "der",
    "die",
    "direct",
    "ec",
    "echtzeitueberweisung",
    "einkauf",
    "einzahlung",
    "einzug",
    "einzugsermaechtigung",
    "eref",
    "erstlastschrift",
    "eur",
    "euro",
    "folgelastschrift",
    "for",
    "from",
    "fuer",
    "girocard",
    "gutschrift",
    "iban",
    "ihr",
    "im",
    "in",
    "instant",
    "invoice",
    "karte",
    "kartennr",
    "kartenumsatz",
    "kartenzahlung",
    "kauf",
    "klarna",
    "kreditkarte",
    "kref",
    "lastschrift",
    "maestro",
    "mastercard",
    "mit",
    "mref",
    "no",
    "nr",
    "number",
    "nummer",
    "of",
    "online",
    "onlineueberweisung",
    "order",
    "pay",
    "payment",
    "paypal",
    "pos",
    "pp",
    "purchase",
    "rechnung",
    "rechnungsnr",
    "rechnungsnummer",
    "ref",
    "reference",
    "referenz",
    "sepa",
    "standing",
    "svwz",
    "the",
    "to",
    "transaction",
    "transfer",
    "ueberweisung",
    "uhr",
    "umsatz",
    "und",
    "visa",
    "vom",
    "von",
    "zahlung",
];

/// What a transaction says about the payment, apart from day and amount.
#[derive(Clone, Debug, Default)]
pub struct Payment {
    /// All words of the name as the bank writes it, also of a payment service
    name: Vec<String>,
    /// Words of its name; empty if nobody is named
    payee: Vec<String>,
    iban: Option<String>,
    /// All words of the text
    text: Vec<String>,
    /// Those that tell something
    purpose: Vec<String>,
    mandate: Option<String>,
    value_date: Option<String>,
    balance_after: Option<i32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Likeness {
    /// Both name a payee, and not the same one
    Different,
    /// Too little is known, or something does not fit
    Doubtful,
    Same,
}

/// How well two lists of words agree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Agreement {
    /// One of them is empty
    Unknown,
    Nothing,
    Partly,
    /// One of them has all words of the other
    Contained,
    Equal,
}

impl Payment {
    /// `own_name` is in the text of many banks, and says nothing about the payment.
    pub fn new(
        booking: &Booking,
        value_date: Option<&str>,
        balance_after: Option<i32>,
        own_name: Option<&str>,
    ) -> Self {
        let name = booking.counterparty.as_deref().unwrap_or_default();
        let text = words(&booking.text);
        // the IBAN of a payment service is the same for every shop
        let service = [name, &booking.text].into_iter().find(|name| !name.trim().is_empty()).unwrap_or_default();
        let (payee, iban) = match is_payment_service(service) {
            true => (merchant(service, &booking.text).map(|shop| payee_words(&shop)).unwrap_or_default(), None),
            false => (payee_words(name), booking.iban.clone()),
        };
        let own = own_name.map(words).unwrap_or_default();
        Payment {
            name: words(name),
            payee: if payee.iter().all(is_generic) { Vec::new() } else { payee },
            iban,
            purpose: text.iter().filter(|word| tells_something(word) && !own.contains(word)).cloned().collect(),
            text,
            mandate: booking.mandate.as_ref().map(|mandate| words(mandate).concat()),
            value_date: value_date.map(str::to_string),
            balance_after,
        }
    }

    fn is_named_in(&self, other: &Payment) -> bool {
        !self.payee.is_empty() && self.payee.iter().all(|word| other.text.contains(word))
    }
}

fn is_generic(word: &String) -> bool {
    GENERIC.contains(&word.as_str())
}

/// Numbers of a contract, an order or a card, not the parts of a date.
fn is_number(word: &str) -> bool {
    let is_year = word.len() == 4 && (word.starts_with("19") || word.starts_with("20"));
    word.chars().filter(char::is_ascii_digit).count() >= 3 && !is_year
}

fn tells_something(word: &String) -> bool {
    !is_generic(word) && (is_number(word) || !word.starts_with(|first: char| first.is_ascii_digit()))
}

/// Also if one of them was cut off.
fn is_same_word(a: &str, b: &str) -> bool {
    a == b || (a.len().min(b.len()) >= 4 && !is_number(a) && !is_number(b) && (a.starts_with(b) || b.starts_with(a)))
}

fn agreement(a: &[String], b: &[String]) -> Agreement {
    if a.is_empty() || b.is_empty() {
        return Agreement::Unknown;
    }
    let all_in = |a: &[String], b: &[String]| a.iter().all(|word| b.contains(word));
    // some banks leave out the spaces, or cut off the end
    let (joined_a, joined_b) = (a.concat(), b.concat());
    let is_cut_off = |long: &str, short: &str| short.len() >= 10 && long.starts_with(short);
    if joined_a == joined_b || (all_in(a, b) && all_in(b, a)) {
        Agreement::Equal
    } else if all_in(a, b) || all_in(b, a) || is_cut_off(&joined_a, &joined_b) || is_cut_off(&joined_b, &joined_a) {
        Agreement::Contained
    } else if a.iter().any(|a| b.iter().any(|b| is_same_word(a, b))) {
        Agreement::Partly
    } else {
        Agreement::Nothing
    }
}

/// Of two transactions with the same day, amount and currency.
pub fn compare(a: &Payment, b: &Payment) -> Likeness {
    let balances = a.balance_after.zip(b.balance_after).map(|(a, b)| a == b);
    match (compare_texts(a, b), balances) {
        (Likeness::Different, _) => Likeness::Different,
        // after another payment of this amount, the balance would be another one
        (_, Some(true)) => Likeness::Same,
        (_, Some(false)) => Likeness::Doubtful,
        (Likeness::Same, None) if contradict(a, b) => Likeness::Doubtful,
        (likeness, None) => likeness,
    }
}

fn compare_texts(a: &Payment, b: &Payment) -> Likeness {
    // the same statement again, also if it says as little as "PayPal, instant transfer"
    if !a.name.is_empty() && a.name == b.name && a.text == b.text && a.iban == b.iban {
        return Likeness::Same;
    }
    let ibans = a.iban.as_ref().zip(b.iban.as_ref());
    let has_same_iban = ibans.is_some_and(|(a, b)| a == b);
    // two accounts of the same person are two payees; a typing error is none
    if !has_same_iban && ibans.is_some_and(|(a, b)| [a, b].iter().all(|iban| checked_iban(iban).is_some())) {
        return Likeness::Different;
    }
    let payee = match agreement(&a.payee, &b.payee) {
        // somebody who collects money for others, or the same one under another name
        Agreement::Nothing if has_same_iban => return Likeness::Doubtful,
        _ if has_same_iban => Agreement::Equal,
        names => names,
    };
    if payee == Agreement::Unknown {
        return compare_purposes(a, b);
    }
    // what the names say already is no purpose
    let purpose = |payment: &Payment| -> Vec<String> {
        let is_name = |word: &&String| a.payee.contains(word) || b.payee.contains(word);
        payment.purpose.iter().filter(|word| !is_name(word)).cloned().collect()
    };
    let purpose = agreement(&purpose(a), &purpose(b));
    match payee {
        Agreement::Equal | Agreement::Contained if purpose == Agreement::Nothing => Likeness::Doubtful,
        Agreement::Equal | Agreement::Contained => Likeness::Same,
        Agreement::Partly if purpose == Agreement::Nothing => Likeness::Different,
        Agreement::Partly => Likeness::Doubtful,
        Agreement::Nothing if a.is_named_in(b) || b.is_named_in(a) => Likeness::Doubtful,
        _ => Likeness::Different,
    }
}

/// If at least one of them names no payee.
fn compare_purposes(a: &Payment, b: &Payment) -> Likeness {
    let is_enough = || {
        let common = a.purpose.iter().filter(|word| b.purpose.contains(word));
        common.map(|word| if is_number(word) { 2 } else { 1 }).sum::<i32>() >= 2
    };
    let nobody_is_named = a.payee.is_empty() && b.payee.is_empty();
    let has_words = |payment: &Payment| payment.purpose.iter().any(|word| !is_number(word));
    match agreement(&a.purpose, &b.purpose) {
        _ if a.is_named_in(b) || b.is_named_in(a) => Likeness::Same,
        Agreement::Equal if nobody_is_named => Likeness::Same,
        Agreement::Equal | Agreement::Contained if is_enough() => Likeness::Same,
        // then the text is all there is, and it often has the name
        Agreement::Nothing if nobody_is_named && has_words(a) && has_words(b) => Likeness::Different,
        _ => Likeness::Doubtful,
    }
}

/// Two payments to the same payee can have the same day and amount, but not the same order number.
fn contradict(a: &Payment, b: &Payment) -> bool {
    let differ = |a: &Option<String>, b: &Option<String>| a.as_ref().zip(b.as_ref()).is_some_and(|(a, b)| a != b);
    let numbers =
        |payment: &Payment| -> Vec<String> { payment.purpose.iter().filter(|word| is_number(word)).cloned().collect() };
    differ(&a.mandate, &b.mandate)
        || differ(&a.value_date, &b.value_date)
        || agreement(&numbers(a), &numbers(b)) == Agreement::Nothing
}

/// Orders several that could be the same: the larger, the closer.
pub fn closeness(a: &Payment, b: &Payment) -> [usize; 7] {
    let common = |a: &[String], b: &[String]| a.iter().filter(|word| b.contains(word)).count();
    let equal = |is_equal: bool| usize::from(is_equal);
    [
        equal(a.balance_after.is_some() && a.balance_after == b.balance_after),
        equal(a.iban.is_some() && a.iban == b.iban),
        equal(a.payee == b.payee),
        equal(a.text == b.text),
        equal(a.value_date.is_some() && a.value_date == b.value_date),
        common(&a.purpose, &b.purpose),
        common(&a.payee, &b.payee),
    ]
}

/// A new transaction that could be a known one.
pub struct Pair<Order> {
    pub new: usize,
    pub known: usize,
    pub likeness: Likeness,
    /// The largest finds each other first
    pub order: Order,
}

/// For each new transaction the known one it is, and how certain that is. Each known one is taken once, and as many as
/// possible are taken: only what is left over is new. What is certain goes before what is doubtful.
pub fn pair_up<Order: Ord>(new: usize, mut pairs: Vec<Pair<Order>>) -> Vec<Option<(usize, Likeness)>> {
    pairs.sort_by(|a, b| b.order.cmp(&a.order).then((a.new, a.known).cmp(&(b.new, b.known))));
    let mut found: Vec<Option<(usize, Likeness)>> = vec![None; new];
    for likeness in [Likeness::Same, Likeness::Doubtful] {
        let taken: HashSet<usize> = found.iter().flatten().map(|(known, _)| *known).collect();
        let mut possible: Vec<Vec<usize>> = vec![Vec::new(); new];
        // who has each known one
        let mut holders: HashMap<usize, usize> = HashMap::new();
        let mut is_placed: Vec<bool> = found.iter().map(Option::is_some).collect();
        for pair in pairs.iter().filter(|pair| pair.likeness == likeness) {
            if found[pair.new].is_none() && !taken.contains(&pair.known) {
                possible[pair.new].push(pair.known);
                if !is_placed[pair.new] && !holders.contains_key(&pair.known) {
                    holders.insert(pair.known, pair.new);
                    is_placed[pair.new] = true;
                }
            }
        }
        // the closest ones can take away the only one that another could be
        let mut tried = HashSet::new();
        for index in 0..new {
            if !is_placed[index] && make_room(index, &possible, &mut holders, &mut tried) {
                tried.clear();
            }
        }
        for (known, new) in holders {
            found[new] = Some((known, likeness));
        }
    }
    found
}

/// Gives a new one a known one, if those that have them can take others.
fn make_room(
    new: usize,
    possible: &[Vec<usize>],
    holders: &mut HashMap<usize, usize>,
    tried: &mut HashSet<usize>,
) -> bool {
    for &known in &possible[new] {
        if !tried.insert(known) {
            continue;
        }
        let holder = holders.get(&known).copied();
        if holder.is_none_or(|holder| make_room(holder, possible, holders, tried)) {
            holders.insert(known, new);
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::{
        Likeness::*,
        *,
    };

    const IBAN: &str = "DE09000000000000000001";
    const OTHER: &str = "DE52000000000000000003";

    /// Name, IBAN and text.
    type Short = (&'static str, &'static str, &'static str);

    fn payment((name, iban, text): Short) -> Payment {
        let filled = |text: &str| Some(text.to_string()).filter(|text| !text.is_empty());
        let booking =
            Booking { counterparty: filled(name), iban: filled(iban), text: text.to_string(), ..Default::default() };
        Payment::new(&booking, None, None, Some("Max Mustermann"))
    }

    #[rstest]
    // the same payee
    #[case::spelling(("Müller GmbH", "", ""), ("MUELLER", "", "Kartenzahlung"), Same)]
    #[case::city(("FRISCHMARKT//MUSTERSTADT/DE", "", ""), ("Frischmarkt Nord", "", ""), Same)]
    #[case::without_spaces(("Moebelhaus Muster", "", ""), ("MOEBELHAUSMUSTER", "", ""), Same)]
    #[case::cut_off(("Hausverwaltung Mustermann und Par", "", ""), ("Hausverwaltung Mustermann und Partner", "", ""), Same)]
    #[case::iban(("Landlord", IBAN, ""), ("", IBAN, "Rent"), Same)]
    #[case::text_says_more(("Landlord", "", "Rent"), ("Landlord", "", "Rent December EREF: 4711"), Same)]
    #[case::shop_behind_a_service(
        ("PayPal Europe S.a.r.l.", OTHER, "Ihr Einkauf bei Tonwelle AB"), ("Tonwelle", "", ""), Same
    )]
    #[case::says_little_twice(("PayPal Europe", OTHER, "Instant transfer"), ("PayPal Europe", OTHER, "Instant transfer"), Same)]
    // the same payee, but something else
    #[case::purpose(("Books", "", "Novel"), ("Books", "", "Calendar"), Doubtful)]
    #[case::order_number(("Books", "", "Your order 4711"), ("Books", "", "Your order 4712"), Doubtful)]
    #[case::iban_with_other_names(("Landlord", IBAN, "Rent"), ("Hausverwaltung", IBAN, "Miete"), Doubtful)]
    // other payees
    #[case::names(("Cinema", "", "Card payment"), ("Theatre", "", "Card payment"), Different)]
    #[case::ibans(("Max Mustermann", IBAN, "Pot"), ("Max Mustermann", OTHER, "Pot"), Different)]
    #[case::shops_behind_a_service(
        ("PayPal Europe", OTHER, "Ihr Einkauf bei Tonwelle"), ("PayPal Europe", OTHER, "Ihr Einkauf bei Buchladen"), Different
    )]
    #[case::first_name_and_purpose(("Hans Meier", "", "Rent"), ("Hans Schulz", "", "Birthday"), Different)]
    #[case::own_name(("Cinema", "", "Max Mustermann"), ("Theatre", "", "Max Mustermann"), Different)]
    // maybe the same one
    #[case::first_name(("Hans Meier", "", ""), ("Hans Schulz", "", ""), Doubtful)]
    #[case::wrong_iban(("Cinema", IBAN, ""), ("Cinema", "DE10000000000000000001", ""), Same)]
    #[case::name_repeated(("Cinema", "", "Cinema 12"), ("Cinema", "", "Ticket"), Same)]
    #[case::named_in_the_text(("Card Services", "", "Theatre Musterstadt"), ("Theatre", "", ""), Doubtful)]
    // one without a payee
    #[case::only_the_kind(("Cinema", "", ""), ("", "", "Card payment"), Doubtful)]
    #[case::kind_as_name(("Cinema", "", ""), ("Kartenzahlung", "", ""), Doubtful)]
    #[case::other_text(("Cinema", "", "Ticket"), ("", "", "Groceries"), Doubtful)]
    #[case::one_word(("Garage Nord", "", "Rent"), ("", "", "Rent"), Doubtful)]
    #[case::same_text(("Garage Nord", "", "Rent garage 7"), ("", "", "Rent garage"), Same)]
    #[case::same_number(("Stadtwerke", "", "Contract 4711"), ("", "", "4711"), Same)]
    #[case::name_in_the_text(("Cinema", "", ""), ("", "", "CINEMA//MUSTERSTADT/DE 18:33"), Same)]
    // two without a payee
    #[case::same_words(("", "", "Savings"), ("", "", "SEPA savings"), Same)]
    #[case::other_words(("", "", "Cinema Card payment"), ("", "", "Theatre Card payment"), Different)]
    #[case::nothing(("", "", ""), ("", "", ""), Doubtful)]
    #[case::only_kinds(("", "", "Card payment"), ("", "", "Card payment"), Doubtful)]
    #[case::only_numbers(("", "", "4711"), ("", "", "Groceries"), Doubtful)]
    fn what_is_the_same_payment(#[case] a: Short, #[case] b: Short, #[case] expected: Likeness) {
        let (a, b) = (payment(a), payment(b));
        assert_eq!((compare(&a, &b), compare(&b, &a)), (expected, expected), "{a:?} {b:?}");
    }

    #[rstest]
    #[case::same_balance(Some(100), Some(100), None, None, "", Same)]
    #[case::other_balance(Some(100), Some(80), None, None, "Books", Doubtful)]
    #[case::one_balance(Some(100), None, None, None, "Books", Same)]
    #[case::value_date(None, None, Some("2026-12-02"), Some("2026-12-03"), "Books", Doubtful)]
    #[case::one_value_date(None, None, Some("2026-12-02"), None, "Books", Same)]
    fn balance_and_value_date_count(
        #[case] balance: Option<i32>,
        #[case] other_balance: Option<i32>,
        #[case] value_date: Option<&str>,
        #[case] other_value_date: Option<&str>,
        #[case] name: &'static str,
        #[case] expected: Likeness,
    ) {
        let with = |balance_after, value_date: Option<&str>| {
            let value_date = value_date.map(str::to_string);
            Payment { balance_after, value_date, ..payment((name, "", "")) }
        };
        assert_eq!(compare(&with(balance, value_date), &with(other_balance, other_value_date)), expected);
    }

    /// The first could be both and is closest to 0, the second can only be 0.
    #[rstest]
    #[case::certain([Same, Same, Same], [Some((1, Same)), Some((0, Same))])]
    // nobody gives up what is certain for somebody else's doubt
    #[case::doubtful([Same, Doubtful, Doubtful], [Some((0, Same)), None])]
    #[case::both_doubtful([Doubtful, Doubtful, Doubtful], [Some((1, Doubtful)), Some((0, Doubtful))])]
    fn as_many_as_possible_are_known(
        #[case] likeness: [Likeness; 3],
        #[case] expected: [Option<(usize, Likeness)>; 2],
    ) {
        let pair = |new, known, likeness, order| Pair { new, known, likeness, order };
        let pairs = vec![pair(0, 0, likeness[0], 3), pair(0, 1, likeness[1], 2), pair(1, 0, likeness[2], 1)];
        assert_eq!(pair_up(2, pairs), expected);
    }
}
