use std::time::Duration;

use rstest::rstest;
use serde_json::json;
use tauri::async_runtime::block_on;

use super::{
    test_server::{
        Request,
        TestServer,
    },
    *,
};

const FIN_API_7: ConnectionRef = ConnectionRef {
    kind: ConnectionType::FinApi,
    id: 7,
};

fn signed_in(server: &TestServer) -> Rentablo {
    Rentablo {
        client: http_client().unwrap(),
        base_url: server.base_url.clone(),
        access_token: "access".into(),
        refresh_token: "refresh".into(),
        poll_interval: Duration::from_millis(1),
        poll_limit: 5,
        username: None,
    }
}

/// Made up anew in every run.
fn password() -> String {
    format!("pw-{:?}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos())
}

fn error_text<T>(result: Result<T, ApiError>) -> String {
    match result {
        Ok(_) => panic!("expected an error"),
        Err(error) => error.to_string(),
    }
}

fn account(id: i64, connection: Option<(i64, &str)>) -> serde_json::Value {
    json!({
        "id": id, "type": "02_cash", "name": format!("Konto {id}"), "currency": "EUR",
        "iban": format!("DE00OWN{id}"), "bankCode": "TESTDEFF", "bankName": "Testbank",
        "accountHolderName": "Erika Mustermann",
        "bankConnectionId": connection.map(|c| c.0), "bankConnectionType": connection.map(|c| c.1),
    })
}

fn transaction(id: i64, kind: &str, amount: f64) -> serde_json::Value {
    json!({
        "id": id, "accountId": 1, "type": kind, "amount": amount, "currency": "EUR",
        "bankBookingDate": "2026-11-30T23:00:00.000Z", "bankBookingDateOnly": "2026-12-01",
        "valueDate": "2026-12-01T23:00:00.000Z", "valueDateOnly": "2026-12-02",
        "purpose": "Einkauf", "literalType": "Kartenzahlung",
        "counterpartName": "Laden", "counterpartIban": "DE00SHOP", "dataQualityStatus": "OK",
    })
}

#[test]
fn sign_in_sends_the_password_once_and_keeps_only_tokens() {
    let password = password();
    let expected = json!({"grant_type": "password", "username": "erika@example.org", "password": password});
    let server = TestServer::start(move |request| {
        let body: serde_json::Value = serde_json::from_str(&request.body).unwrap();
        assert_eq!(request.target, "/api/oauth/access_token");
        assert_eq!(body, expected);
        (200, json!({"access_token": "a1", "refresh_token": "r1", "username": "erika", "token_type": "Bearer"}).to_string())
    });

    let rentablo = block_on(Rentablo::sign_in_at(&server.base_url, "erika@example.org", &password)).unwrap();

    assert_eq!(rentablo.access_token, "a1");
    assert_eq!(rentablo.refresh_token(), "r1");
    assert_eq!(rentablo.username(), Some("erika"));
}

#[rstest]
#[case(401, "{}", "E-mail or password is not correct")]
#[case(202, r#"{"secret":"s","authMethod":"TOTP"}"#, "two-factor")]
#[case(417, "{}", "deactivated")]
#[case(503, "<html>erika@example.org PASSWORD</html>", "HTTP 503")]
#[case(200, r#"{"access_token":"PASSWORD"}"#, "no refresh token")]
fn failed_sign_in_is_explained_without_leaking(#[case] status: u16, #[case] body: &'static str, #[case] expected: &str) {
    let password = password();
    let reply = body.replace("PASSWORD", &password);
    let server = TestServer::start(move |_| (status, reply.clone()));
    let message = error_text(block_on(Rentablo::sign_in_at(&server.base_url, "erika@example.org", &password)));

    assert!(message.contains(expected), "{message}");
    assert!(!message.contains(&password), "{message}");
}

#[rstest]
#[case(json!({"access_token": "a2", "refresh_token": "r2"}), "r2")]
#[case(json!({"access_token": "a2"}), "r1")]
fn resume_uses_a_rotated_token_if_there_is_one(#[case] reply: serde_json::Value, #[case] expected: &str) {
    let server = TestServer::start(move |request| {
        let body: serde_json::Value = serde_json::from_str(&request.body).unwrap();
        assert_eq!(body, json!({"grant_type": "refresh_token", "refresh_token": "r1"}));
        (200, reply.to_string())
    });

    let rentablo = block_on(Rentablo::resume_at(&server.base_url, "r1")).unwrap();

    assert_eq!(rentablo.access_token, "a2");
    assert_eq!(rentablo.refresh_token(), expected);
}

#[rstest]
#[case(401, "Sign in again")]
#[case(503, "HTTP 503")]
fn resume_tells_an_expired_sign_in_from_an_outage(#[case] status: u16, #[case] expected: &str) {
    let server = TestServer::start(move |_| (status, "{}".into()));
    let message = error_text(block_on(Rentablo::resume_at(&server.base_url, "r1")));
    assert!(message.contains(expected), "{message}");
}

#[test]
fn bank_search_returns_ids_that_can_be_connected() {
    let server = TestServer::start(|request| {
        assert_eq!(request.target, "/api/v1/banks?search=C24+%26+Co&perPage=50");
        assert_eq!(request.authorization.as_deref(), Some("Bearer access"));
        let bank = |slug: &str, kind: &str, city: Option<&str>, supported: bool| {
            json!({"slug": slug, "name": format!("Bank {slug}"), "city": city, "multibankingApiProvider": kind, "isSupported": supported})
        };
        let banks = [
            bank("280031", "FIN_API", Some("Mannheim"), true),
            bank("TradeRepublic", "WEALTH_API", None, true),
            bank("1", "FIN_API", None, false),
        ];
        (200, json!({ "banks": banks }).to_string())
    });

    let banks = block_on(signed_in(&server).search_banks(" C24 & Co ")).unwrap();

    let found: Vec<_> = banks.iter().map(|bank| (bank.id.as_str(), bank.name.as_str())).collect();
    assert_eq!(
        found,
        [("FIN_API:280031", "Bank 280031 (Mannheim)"), ("WEALTH_API:TradeRepublic", "Bank TradeRepublic")]
    );
}

#[test]
fn bank_search_needs_two_letters() {
    let server = TestServer::start(|_| panic!("no request expected"));
    assert!(block_on(signed_in(&server).search_banks(" c ")).unwrap().is_empty());
}

#[test]
fn connecting_a_bank_opens_the_web_form() {
    let server = TestServer::start(|request| {
        let body: serde_json::Value = serde_json::from_str(&request.body).unwrap();
        assert_eq!((request.method.as_str(), request.target.as_str()), ("POST", "/api/v2/tppWebForms"));
        assert_eq!(
            body,
            json!({"bankSlug": "280031", "multibankingApiProvider": "FIN_API", "redirectUrl": "http://localhost:8888/rentablo"})
        );
        (200, json!({"id": "t", "startWebFormFlowUrl": "https://sandbox.wealthapi.eu/form/t"}).to_string())
    });

    let connection = block_on(signed_in(&server).connect_bank("http://localhost:8888", "FIN_API:280031")).unwrap();

    assert_eq!(connection.id.as_deref(), Some("t"));
    assert_eq!(connection.link.as_deref(), Some("https://sandbox.wealthapi.eu/form/t"));
}

#[test]
fn confirming_again_names_the_existing_connection() {
    let server = TestServer::start(|request| {
        let body: serde_json::Value = serde_json::from_str(&request.body).unwrap();
        assert_eq!(
            body,
            json!({"bankConnectionId": 7, "multibankingApiProvider": "FIN_API", "redirectUrl": "http://localhost:8888/rentablo"})
        );
        (200, json!({"id": "t", "startWebFormFlowUrl": "https://sandbox.wealthapi.eu/form/t"}).to_string())
    });

    let link = block_on(signed_in(&server).confirm_again("http://localhost:8888", FIN_API_7)).unwrap();
    assert_eq!(link, "https://sandbox.wealthapi.eu/form/t");
}

#[rstest]
#[case(417, "Connect the bank again")]
#[case(401, "ended the session")]
#[case(500, "HTTP 500")]
fn failed_web_form_says_what_to_do(#[case] status: u16, #[case] expected: &str) {
    let server = TestServer::start(move |_| (status, "{}".into()));
    let error = error_text(block_on(signed_in(&server).confirm_again("http://localhost:8888", FIN_API_7)));
    assert!(error.contains(expected), "{error}");
}

#[rstest]
#[case("file:///etc/passwd")]
#[case("http://example.org/form")]
#[case("javascript:alert(1)")]
fn only_encrypted_web_form_links_are_opened(#[case] link: &'static str) {
    let server = TestServer::start(move |_| (200, json!({"id": "t", "startWebFormFlowUrl": link}).to_string()));
    let message = error_text(block_on(signed_in(&server).confirm_again("http://localhost:8888", FIN_API_7)));
    assert!(message.contains("web form"), "{message}");
}

#[test]
fn only_connected_cash_accounts_are_offered() {
    let server = TestServer::start(|request| {
        assert_eq!(request.target, "/api/v1/accounts?type=02_cash");
        let mut depot = account(3, Some((7, "FIN_API")));
        depot["type"] = json!("01_depot");
        let accounts =
            [account(1, Some((7, "FIN_API"))), account(2, Some((7, "WEALTH_API"))), depot, account(4, None)];
        (200, json!({ "accounts": accounts }).to_string())
    });
    let rentablo = signed_in(&server);

    let ids = |accounts: Vec<RentabloAccount>| accounts.iter().map(|account| account.id).collect::<Vec<_>>();
    assert_eq!(ids(block_on(rentablo.cash_accounts(None)).unwrap()), [1, 2]);
    assert_eq!(ids(block_on(rentablo.cash_accounts(Some(&[FIN_API_7]))).unwrap()), [1]);
}

#[test]
fn waits_until_the_import_is_finished() {
    let polls = std::sync::atomic::AtomicUsize::new(0);
    let server = TestServer::start(move |_| {
        let status = match polls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) {
            0 | 1 => "IN_PROGRESS",
            _ => "READY",
        };
        (200, json!({"id": 7, "updateStatus": status, "bank": {"id": 280031}}).to_string())
    });

    block_on(signed_in(&server).wait_until_imported(FIN_API_7)).unwrap();
    assert_eq!(server.requests(), ["GET /api/v2/bankConnections/7"; 3]);
}

#[rstest]
#[case("SUCCESS", None)]
#[case("FAILED", Some("could not be read"))]
#[case("IN_PROGRESS", Some("still"))]
fn wealth_api_import_has_its_own_status(#[case] status: &'static str, #[case] expected_error: Option<&str>) {
    let server = TestServer::start(move |request| {
        assert_eq!(request.target, "/api/v3/wealth_api/bank_connections/9");
        let data = json!({"id": "9", "type": "bank_connections", "meta": {"connection_status": status}});
        (200, json!({ "data": data }).to_string())
    });
    let connection = "WEALTH_API:9".parse().unwrap();

    let result = block_on(signed_in(&server).wait_until_imported(connection));
    match expected_error {
        None => result.unwrap(),
        Some(text) => {
            let message = error_text(result);
            assert!(message.contains(text), "{message}");
        }
    }
}

/// Answers the calls of a background update; `update` is the reply to the update itself.
fn bank_refresh_server(stale: bool, background: bool, update: (u16, serde_json::Value), finished_as: &'static str) -> TestServer {
    TestServer::start(move |request: &Request| match (request.method.as_str(), request.target.as_str()) {
        ("GET", "/api/v1/accounts/manualSyncRequired?accountId=1&accountId=2&cutoff=1") => {
            let status = json!({"accountId": 1, "manualSyncRequired": stale, "backgroundSyncPossible": background});
            (200, json!({ "syncStatuses": [status] }).to_string())
        }
        ("GET", "/api/v2/bankConnections/7") => {
            (200, json!({"id": 7, "updateStatus": "READY", "bank": {"id": 280031}}).to_string())
        }
        ("PUT", "/api/v2/bankConnections/7/update") => {
            assert_eq!(request.body, r#"{"bankId":280031}"#);
            (update.0, update.1.to_string())
        }
        ("GET", "/api/v2/bankConnections/updateProcess/p1") => {
            (200, json!({"processId": "p1", "status": finished_as}).to_string())
        }
        (method, target) => panic!("unexpected request: {method} {target}"),
    })
}

#[rstest]
#[case::background_update(true, true, (200, json!({"processId": "p1", "status": "IN_PROGRESS"})), "SUCCESS", BankRefresh::UpToDate)]
#[case::bank_refuses(true, true, (200, json!({"processId": "p1", "status": "IN_PROGRESS"})), "FAILED", BankRefresh::NeedsConfirmation)]
#[case::web_form_required(true, true, (401, json!({"detail": "WEB_FORM_REQUIRED"})), "-", BankRefresh::NeedsConfirmation)]
#[case::web_form_required_but_fresh(false, true, (401, json!({"detail": "WEB_FORM_REQUIRED"})), "-", BankRefresh::UpToDate)]
#[case::stale_without_background(true, false, (500, json!({})), "-", BankRefresh::NeedsConfirmation)]
#[case::fresh_without_background(false, false, (500, json!({})), "-", BankRefresh::UpToDate)]
fn bank_refresh_asks_the_user_only_when_needed(
    #[case] stale: bool,
    #[case] background: bool,
    #[case] update: (u16, serde_json::Value),
    #[case] finished_as: &'static str,
    #[case] expected: BankRefresh,
) {
    let server = bank_refresh_server(stale, background, update, finished_as);
    let refresh = block_on(signed_in(&server).refresh_from_bank(FIN_API_7, &["1".into(), "2".into()])).unwrap();
    assert_eq!(refresh, expected);
}

fn transaction_server(first_page: i64, pages: Vec<Vec<serde_json::Value>>, total: usize) -> TestServer {
    TestServer::start(move |request| {
        if request.target == "/api/v1/accounts?id=1" {
            return (200, json!({"accounts": [account(1, Some((7, "FIN_API")))]}).to_string());
        }
        let base = "/api/v1/transactions?accountId=1&perPage=500&order=id+asc";
        let page = match request.target.strip_prefix(base).expect(&request.target) {
            "" => first_page,
            rest => rest.strip_prefix("&page=").unwrap().parse().unwrap(),
        };
        let content = pages.get((page - first_page) as usize).cloned().unwrap_or_default();
        (200, json!({"transactions": content, "paging": {"page": page, "perPage": 500, "totalCount": total}}).to_string())
    })
}

fn booked(server: &TestServer) -> Vec<Transaction> {
    block_on(signed_in(server).get_account_transactions("1")).unwrap().transactions.booked
}

#[rstest]
#[case::pages_count_from_zero(0)]
#[case::pages_count_from_one(1)]
fn all_pages_are_read(#[case] first_page: i64) {
    let pages = vec![
        vec![transaction(1, "withdrawal", -1.0), transaction(2, "withdrawal", -1.0)],
        vec![transaction(3, "withdrawal", -1.0)],
    ];
    let ids: Vec<_> = booked(&transaction_server(first_page, pages, 3)).into_iter().map(|t| t.transaction_id.unwrap()).collect();
    assert_eq!(ids, ["1", "2", "3"]);
}

#[test]
fn missing_transactions_are_an_error_instead_of_a_gap() {
    let server = transaction_server(0, vec![vec![transaction(1, "withdrawal", -1.0)]], 2);
    let message = error_text(block_on(signed_in(&server).get_account_transactions("1")));
    assert!(message.contains("1 of 2"), "{message}");
}

#[rstest]
#[case("withdrawal", -3.5, "-3.5", ("DE00OWN1", "DE00SHOP"))]
#[case("withdrawal", 3.5, "-3.5", ("DE00OWN1", "DE00SHOP"))]
#[case("deposit", 3.5, "3.5", ("DE00SHOP", "DE00OWN1"))]
#[case("interest", 1234.56, "1234.56", ("DE00SHOP", "DE00OWN1"))]
#[case("tax", -0.07, "-0.07", ("DE00OWN1", "DE00SHOP"))]
fn money_flows_from_debtor_to_creditor(
    #[case] kind: &str,
    #[case] amount: f64,
    #[case] expected_amount: &str,
    #[case] (debtor, creditor): (&str, &str),
) {
    let booked = booked(&transaction_server(0, vec![vec![transaction(1, kind, amount)]], 1));

    let transaction = &booked[0];
    assert_eq!(transaction.transaction_amount.amount, expected_amount);
    assert_eq!(transaction.debtor_account.as_ref().unwrap().iban.as_deref(), Some(debtor));
    assert_eq!(transaction.creditor_account.as_ref().unwrap().iban.as_deref(), Some(creditor));
    assert_eq!(transaction.booking_date.as_deref(), Some("2026-12-01"));
    assert_eq!(transaction.value_date.as_deref(), Some("2026-12-02"));
    assert_eq!(transaction.remittance_information_unstructured.as_deref(), Some("Einkauf"));
    assert_eq!(transaction.bank_transaction_code.as_deref(), Some("Kartenzahlung"));
}

#[test]
fn invented_balancing_entries_are_left_out() {
    let mut adjusting = transaction(1, "deposit", 100.0);
    adjusting["isAdjustingEntry"] = json!(true);
    let booked = booked(&transaction_server(0, vec![vec![adjusting, transaction(2, "withdrawal", -1.0)]], 2));
    assert_eq!(booked.len(), 1);
}

#[test]
fn unreadable_replies_do_not_show_bank_data() {
    let server = TestServer::start(|_| (200, r#"{"accounts": "DE00SECRET"}"#.into()));
    let message = error_text(block_on(signed_in(&server).cash_accounts(None)));
    assert!(!message.contains("SECRET"), "{message}");
}

#[rstest]
#[case("FIN_API:7", Some(FIN_API_7))]
#[case("FIN_API:", None)]
#[case("7", None)]
#[case("OTHER:7", None)]
fn connection_ids_survive_the_database(#[case] stored: &str, #[case] expected: Option<ConnectionRef>) {
    assert_eq!(stored.parse().ok(), expected);
    if let Some(connection) = expected {
        assert_eq!(connection.to_string(), stored);
    }
}
