# Load Live Data via Rentablo into Database

Rentablo is a user-facing tenant of the [wealthAPI](https://wealthapi.eu). One Rentablo login gives access to many banks, and no API key of our own is needed: wealthAPI lets individuals use the API with the login of a partner such as Rentablo ([source](https://wealthapi.atlassian.net/wiki/spaces/PD/pages/558596098)).

- API description: <https://sandbox.rentablo.de/apiDocumentation/swagger>
- Bank web form: <https://wealthapi.atlassian.net/wiki/spaces/PD/pages/205488143/Using+the+wealthAPI+PSD2+TPP+web+form>

---

## Design

| Decision | Reason |
| --- | --- |
| Sign in with e-mail and password, store only the refresh token | The password is never written anywhere. The token sits unencrypted in `config_json`, like the GoCardless secret, and is not sent to the user interface. |
| Two systems: `sandbox` (default) and `production` | They share the API but not the accounts. The system cannot change while accounts of the other one exist. |
| One Rentablo user | Another user's sign-in is refused while accounts exist, because it could not read them. The user name is stored next to the token for this. |
| Cash accounts only (`02_cash`) | YouFinance knows transactions, but no holdings. |
| Identify transactions by Rentablo's id | Date, amount and IBANs cannot tell two equal card payments on one day apart. |

Considered and rejected: connecting banks only on the Rentablo website (less code, but constant switching between the two), and a generic wealthAPI provider with client id and secret (wealthAPI gives no keys to individuals).

Not supported: accounts with two-factor sign-in, and accounts that are maintained by hand at Rentablo.

---

## Connecting

1. `sign_in_to_rentablo` exchanges the password for tokens and adds every cash account that is already connected at Rentablo.
2. `search_rentablo_banks` searches the bank list. Bank ids look like `FIN_API:280031`, because the slug is only unique per banking API.
3. `connect_bank_account_phase_1` creates a web form (`POST /v2/tppWebForms`) and the app opens it in the browser.
4. The browser returns to `http://localhost:8888/rentablo`. The backend waits until Rentablo has loaded the bank's data and adds the accounts. Without a `bankConnectionId` the form was closed or the bank could not be connected.
5. The `rentablo-connection` event tells the user interface about each step.

`confirm_rentablo_connection` opens the same form for an existing connection, which renews the bank's permission.

Deleting an account removes it from YouFinance only. It comes back with the next sign-in.

## Syncing

1. Once per bank connection: `GET /v1/accounts/manualSyncRequired`. If a background update is possible, the bank is asked for new data first. If the data is older than a day and only the user can renew it, the sync reports the connection in `needs_confirmation`.
2. `GET /v1/transactions` loads all pages. An incomplete list is an error, never a silent gap.
3. Rentablo may replace the refresh token on every use, so the new one is stored immediately.

A failing account or bank does not stop the others. What the user has to know is in the returned `BankAccountSyncReport`. `sync_all_accounts` has no report: it tries every account and then fails with these messages, so that its callers only have to handle an error.

## Field Mapping

| Rentablo | `transactions` |
| --- | --- |
| `amount`, sign by `type` (`withdrawal`, `deposit`) | `amount_minor` |
| `bankBookingDateOnly` | `booking_date` |
| `valueDateOnly` | `value_date` |
| `purpose` | `remittance_information` |
| `literalType` | `booking_text` |
| counterpart and own account | outgoing: own account is debtor; incoming: own account is creditor |
| `id` | `transaction_providers.external_id` |

Entries with `isAdjustingEntry` are skipped. Rentablo invents them to balance accounts.

## Deduplication

- A known `(provider_id, external_id)` is skipped.
- Otherwise a payment that another provider already delivered is linked instead of stored twice: same date and amount, same own account (`bank_accounts.iban`) and same counterpart IBAN. Each stored payment is matched at most once.
- If the IBAN of one of the two accounts is unknown, debtor and creditor IBAN must both be equal.
- Without any IBAN, only payments of the same account are compared.

**Limit:** this recognises payments from CSV and MTA files. GoCardless accounts are stored without their IBAN, and banks often leave it out of the transactions too. Connecting the same account through GoCardless and Rentablo therefore stores many payments twice. In doubt a payment is stored twice rather than lost. The same happens if Rentablo gives a stored payment a new id while the account stays.

When an account is deleted, the Rentablo ids on matching payments of other accounts are removed too, so that the account can come back with new ids.

## Trying it without a login

Debug builds use `YOUFINANCE_RENTABLO_URL` instead of the real address, for example for a local stand-in like `src-tauri/src/banking/providers/rentablo/test_server.rs`.
