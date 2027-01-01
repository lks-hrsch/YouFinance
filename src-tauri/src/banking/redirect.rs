//! Reads the redirect that the browser sends to the app after a bank was connected.

use super::providers::rentablo::{
    structs::{
        ConnectionRef,
        ConnectionType,
    },
    REDIRECT_PATH,
};

#[derive(Debug, PartialEq, Eq)]
pub enum Redirect {
    GoCardless { reference: String },
    Rentablo(RentabloRedirect),
}

#[derive(Debug, PartialEq, Eq)]
pub struct RentabloRedirect {
    /// Empty if the user closed the web form or the bank could not be connected.
    pub connections: Vec<ConnectionRef>,
    pub is_update: bool,
}

/// Returns `None` for anything else the browser asks for, such as the favicon.
pub fn parse_redirect(request: &str) -> Option<Redirect> {
    let target = request.lines().next()?.split(' ').nth(1)?;
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let values = |name: &'static str| {
        query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .filter(move |(key, _)| *key == name)
            .map(|(_, value)| value)
    };

    if path.trim_end_matches('/') == REDIRECT_PATH {
        let kind: Option<ConnectionType> = values("bankConnectionType").next().and_then(|kind| kind.parse().ok());
        let connections = values("bankConnectionId")
            .filter_map(|id| Some(ConnectionRef { kind: kind?, id: id.parse().ok()? }))
            .collect();
        return Some(Redirect::Rentablo(RentabloRedirect {
            connections,
            is_update: values("flow").next() == Some("update"),
        }));
    }
    let reference = values("ref").next()?.to_string();
    Some(Redirect::GoCardless { reference })
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn fin_api(ids: &[i64], is_update: bool) -> Option<Redirect> {
        let connections = ids.iter().map(|id| ConnectionRef { kind: ConnectionType::FinApi, id: *id }).collect();
        Some(Redirect::Rentablo(RentabloRedirect { connections, is_update }))
    }

    #[rstest]
    #[case::import("/rentablo?bankConnectionId=12&bankConnectionType=FIN_API&flow=import", fin_api(&[12], false))]
    #[case::several("/rentablo?bankConnectionId=1&bankConnectionId=2&bankConnectionType=FIN_API", fin_api(&[1, 2], false))]
    #[case::update("/rentablo/?flow=update&bankConnectionType=FIN_API&bankConnectionId=3&batchId=x", fin_api(&[3], true))]
    #[case::closed("/rentablo", fin_api(&[], false))]
    #[case::unknown_type("/rentablo?bankConnectionId=1&bankConnectionType=OTHER", fin_api(&[], false))]
    #[case::gocardless("/?ref=abc-1", Some(Redirect::GoCardless { reference: "abc-1".into() }))]
    #[case::gocardless_more("/?ref=abc&x=1", Some(Redirect::GoCardless { reference: "abc".into() }))]
    #[case::favicon("/favicon.ico", None)]
    fn redirects_are_told_apart(#[case] target: &str, #[case] expected: Option<Redirect>) {
        let request = format!("GET {} HTTP/1.1\r\nHost: localhost:8888\r\nReferer: http://x/?ref=no\r\n\r\n", target);
        assert_eq!(parse_redirect(&request), expected);
    }

    #[test]
    fn garbage_is_ignored() {
        assert_eq!(parse_redirect(""), None);
        assert_eq!(parse_redirect("ref=1"), None);
    }
}
