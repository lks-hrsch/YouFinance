# Transactions and recurring payments

When something is due next can be seen from the transactions. So nobody has to enter it: YouFinance finds the payments that
come back, connects them with the budget, and uses their dates wherever a due date is needed. An agent gets all of it over MCP
([Agent access over MCP](./agent-access-over-mcp.md)).

## Getting transactions in

Three ways end up in the same table: a bank connection, a statement imported in the app, and the tool `import_transactions`.
The tool takes a file ([CSV](./load-csv-data-into-database.md) or [MT940](./load-mta-data-into-database.md)) or plain rows, so
an agent can hand over what it read elsewhere, for example in a PDF.

- **Importing twice adds nothing.** A transaction is known if the account has one with the same day, amount and currency whose
  payee, IBAN and text do not contradict it. Each known one counts once, so two equal payments in one file are both kept, and
  overlapping statements do no harm, whatever mix of files and rows they come from.
- **Another payee is another payment**, also with the same day and amount. In doubt, for example if one of the two names no
  payee, nothing is added, and `warnings` names day and amount. Importing both together adds the second one.
- **Import after connecting, not before.** What a bank connection has stored is recognised by an import. The other way round,
  a sync compares day, amount and the IBANs of both sides exactly. It recognises an imported row only if the account had its
  IBAN and the row had `counterparty_iban`, and adds all others a second time.
- It works completely or changes nothing. What looks odd comes back in `warnings`.
- `own_transfer` on a row says whether it is a transfer between your own accounts, and wins over what is worked out. Importing
  a known row again with another value changes it, unless it is in doubt whether it is the same one.
- The file has to belong to the account: if both have an IBAN, it must be the same. A file of another account of the app is
  refused, also if the IBAN of that account is only known from its statements.

[`doc/examples/transactions/`](../examples/transactions) has 14 months of made-up statements that fit the
[demo plan](../examples/demo-plan.json), one file per account.

## Transfers between own accounts

They are neither income nor spending, so `transactions` leaves them out of its sums unless asked. What counts, in this order:

1. `own_transfer`, if the import said so.
2. The IBAN of the other side is the one of another own account. Accounts get their IBAN with `set_account`, or it is read
   from their statements.
3. Another own account has the same amount in the other direction within 3 days. Of several, the nearest two belong together,
   and each transaction belongs to one transfer only.

Joint accounts are not own accounts here. Their payments are listed, but they are in no sum unless you ask for that account.

## What is recurring

Transactions are taken apart by account, direction, currency and payee. The payee is the IBAN or the name without legal form,
numbers, city and courtesies; behind PayPal, Klarna and the like it is the shop, if the text names it. A short name belongs to
a longer one only if no other payee begins with it: "Hans" is not "Hans Meier" if there is a "Hans Schulz" too. Within a payee,
a recurring payment is a chain of transactions every 1, 2, 3, 6 or 12 months:

| Kind | Needs |
| --- | --- |
| Equal amounts | 3 payments within 5 days of their day; stricter if the payee has many other transactions |
| A price change | The new amount goes on where the old one stopped, at most twice or half as much |
| Similar amounts (up to 25 % apart) | 3 payments right on their day, or 4 within 3 days, and little else from this payee |
| Any amounts | 4 payments right on their day, or 6 within 2 days, and hardly anything else from this payee |
| Every 6 or 12 months | 2 payments within 10 days of their day, and hardly anything else from this payee |

A quarter of the payments may be missing, but never two in a row. Each chain has a nominal day: the day of the month that
explains most of its transactions if banks book on the next working day (or, for many salaries, on the one before). The TARGET
calendar decides what a working day is.

A payment that is more than 5 days overdue is `late`, after the next one is missing too it is `ended`; bills every 6 or 12
months get 14 and 60 days. This is judged by the last day for which the account has transactions, so an old statement does not
make everything late. Two things end a payment regardless of that: its account has been empty for five weeks, or the same
payment (payee, rhythm and about the same amount) goes on from another account.

**What was booked only once is not recurring yet**, and an account with three months of transactions shows nothing yearly. The
answer names the days that are known for each account.

## Connection with the budget

An item of the budget finds its transactions by the first of these that fits:

1. **`payee`** of the item: the counterparty, its IBAN, or words of the text. All words have to occur; `;` separates
   alternatives. Once it is set, nothing else counts.
2. **The name of the item** in the counterparty or the text, in the same rhythm and with an amount up to 25 % apart. Savings
   also match a transfer to the account of their pot.
3. **One word of its name**, such as "internet", or a part of it ("Dog insurance" and "Petinsurance"), if the amount is at
   most 25 % apart and the rhythm is the same. A yearly bill that was booked once needs the exact amount, or a word that
   only this payee has.
4. **The exact amount in the same rhythm**, if only one payment and only one item fit.

The plan knows the interval. So for a bill every 6 or 12 months, or one with a `payee`, a single payment in the last interval is
enough to know when the next one is due. For a bill every 6 or 12 months that date is a rough one (`due_is_rough`): the first
bill of a contract is often late, so the next one can come weeks earlier. Costs that depend on behaviour, such as food, collect their transactions through
`payee`, everything from these payees, but get no due date.

If two items want the same payment, the one whose amount fits better gets it, or the one with the longer name. If both fit
equally well, neither does.

If a payment stops and a new payee has the name of the item or fits its `payee`, the new one takes over with its first
payment, for example after a change of the energy supplier. Nothing is expected from the one before any more. Another payment
to the same payee is a new contract only if it comes at least 120 days later and costs about the same; otherwise it is taken
for a final bill. That one belongs to the item, like the bills of earlier years, but it does not say when the next one is due.

What is ambiguous is not connected. `recurring_payments` lists it with candidates and reasons, so that you or your agent can
decide and set `payee`. If only the amount fits, a payment is no candidate if its text has the name of another item, or if it
was booked on another account than the one that pays the item, unless the amount is exact and comes back in a rhythm.

What follows from a connection:

- **Due date.** Used wherever the plan has none. A due date that was entered always wins.
- **Full amount or share.** For split costs without `debit`, the amount booked answers it, unless it lies in between.
- **When the others pay.** For split costs debited in full without `others_pay_days_after`, the last transfer of the others
  answers it: money from somebody else than the payee of the bill, with a word of the item's or the payee's name in the text
  and about the amount of their part. For a bill every few months it can also be a monthly share of their part. A transfer
  older than one interval and 60 days says nothing any more.
- **Open bills.** A bill that is booked does not count any more in `reserve_target` and `upcoming_payments`, even if it came
  early. One that is due but not booked still does, for up to 31 days, and it stays the next due date of its item. If the transactions end before the bill, it counts as
  paid after its day, as without transactions.
- **Hints** in `overview`: payments that did not come, amounts that differ from the plan by more than 2 %, and recurring
  payments that are not in the plan.

All of this is worked out for every question and never stored. `budget` shows it next to the item in `booked`; the item itself,
`export_plan` and the history of an item contain only what was entered.

## Until payday

`until_payday` takes the last balance of the account on which the salary arrives, subtracts every payment that is still expected
before the next salary, adds what is expected to come in, and divides the rest by the days. Expected is what comes back
regularly, and what an item of the budget knows from a single payment, such as a yearly bill. If the plan has a new price since
the last payment, that one counts. Transfers to your own pots count as payments. Food and other irregular spending is not set
aside.

The salary itself never counts, also if it is late. If the balance is newer than the last transaction, what was due in between
should be in it already: it is not counted, but named.

`missing` says what makes the answer uncertain: no salary found or a late one, a balance that is older than the last
transactions or than a week, and bills that are not counted, because they are only in the plan or nobody knows when they are due.

## In the app

- **Transactions → All transactions**: search, filters, sums and the development per month, one by one or grouped by month,
  payee or budget item. *Import statement* adds a file and says what was new.
- **Transactions → Recurring payments**: what comes back, how often, when next, and which budget item it is. A row opens to the
  payments behind it. At the top are the questions only you can answer. One click stores the `payee` with the item and can be
  undone; *Add to budget* opens a new item that is already filled in.
- **Budget**: a due date with the sign of a bank comes from the transactions and is not stored. Where the bank books another
  amount, the line offers to use it from the month of the change; the months before keep theirs. *Recognise by* in an item is
  its `payee`.
- **Overview → Until payday**: what is left, per day, and what is still expected. Without transactions the panel is not there.

![Recurring payments with made-up data](../images/recurring-payments.webp)

## Limits

- Weekly payments are not found, and neither are payments every 4 weeks.
- Two contracts with the same payee whose amounts both change every time cannot be told apart.
- A shop where the same round amount is paid again and again can look like a contract by chance. In 180 generated shops with
  random purchases that never happened with prices in cents, and 5 times when all prices were whole euros.
- Other currencies are recognised, but not converted: they are not in sums, and not connected with the budget.
- Holidays that only some federal states have are not known.
