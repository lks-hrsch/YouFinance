# Budget, pots, wealth and goals

Planning answers the questions a personal finance spreadsheet answers: what comes in, what goes out, what goes where on
payday, what you own and owe, and how far you are from your goals. An agent gets the answers over MCP
([Agent access over MCP](./agent-access-over-mcp.md)); the app shows the same figures on the pages Overview, Budget,
Portfolio, Wealth and Goals. How a portfolio is broken down into single companies has
[its own document](./portfolio-breakdown.md).

![Budget with made-up data](../images/budget.webp)

## Getting your plan in

There are three ways, and they can be mixed:

1. **Enter it in the app**, item by item on the page Budget.
2. **Let your agent do it.** Give it your spreadsheet and ask it to fill YouFinance; it has a tool for every entry.
3. **Import a plan file** (Settings → Plan & assumptions, or the tool `import_plan`). [`demo-plan.json`](../examples/demo-plan.json)
   is a complete example with made-up data, and `export_plan` writes your own plan in the same format.

In a plan file, a list that is present replaces what is stored, and a list that is left out stays untouched. Accounts and
securities are matched by name or ISIN and updated, because transactions and fund holdings hang on them. The import is one
transaction: it works completely or changes nothing. `dry_run` checks a file without writing.

Balances come from the plan file or are entered by hand. An import adds to the known balances and replaces those of the same
day. An account with imported statements also takes them from the balance after each booking in euros, and a depot without a
recorded balance is worth the sum of its positions. Transactions themselves are
[a topic of their own](./recurring-payments.md).

Between and before the known balances, the app counts from the transactions, so the history goes back to the first booking.
This works for accounts with money in euros only: what a depot was worth in the past has to be recorded. To add an account
that no longer exists, import its transactions and record a balance of zero on the day it was closed. It then counts in the
past, and is listed in one line below the accounts from five weeks after that day.

## Budget items

An item has an amount, an interval and a number of people. **My monthly share = amount / interval / people.** Everything else
follows from that.

| Field | Meaning |
| --- | --- |
| `kind` | `income`, `expense` or `saving` |
| `cost_type` | `fixed` (contracts and bills), `security` (insurance, pension), `variable` (depends on behaviour) |
| `essential` | Without it, the item is shown as "extra" and counts as optional |
| `area` | Area of life, e.g. housing or mobility |
| `amount`, `interval_months`, `split_by` | The bill as it arrives, how often, and how many people share it |
| `pot` | Sub-account that receives the monthly share on payday. For income: where it arrives, if not on the main account |
| `covered_by_emergency_fund` | Costs that go on without income; their sum is what the emergency fund has to cover per month |
| `paid_by` | Somebody else pays all of it: listed, but not part of the budget |
| `valid_from`, `valid_to` | A changed amount is a new version of the item, so past months keep their figures |
| `payee` | Identifies the transactions of the item if its name does not, see [Recurring payments](./recurring-payments.md#connection-with-the-budget) |
| `due_date`, `debit`, `others_pay_days_after` | Needed for the bills account, see below. They come from the transactions if those show them |

The versions of an item never overlap. If the start of a version moves, the end of the one before moves along. A new last day
ends the item, later versions are removed. Deleting a later version undoes that change, deleting the first one deletes the item.
Name, payee and place in the list apply to all versions.

## Transfers on payday

Every pot receives the monthly shares of its items. Income that arrives in the pot itself makes the transfer smaller, e.g. a
fuel card that the employer tops up. Pots can be grouped for one common transfer, belong to an account and have
a cap. For each pot, the app also shows how much portfolio would pay it forever at the withdrawal rate
(`monthly × 12 / withdrawal rate`), and how much of that is there already.

## What has to be on the bills account

Yearly and quarterly bills are paid from money put aside monthly. `reserve_target` answers how much has to be there on a given
day. Every item carries itself:

```
target = the largest value over its due dates D of
         outflows until D − refills until D − what the others pay before D
```

A bill due before the next refill counts in full; a later one counts with the part that should have been saved by now. Due dates
and refills that fall on a weekend or a bank holiday move to the next bank working day (TARGET calendar).

So the target is the smallest balance with which every bill can be paid while the monthly share keeps coming in. Mostly the next
bill decides, but all bills of the next 28 years count, because a later one can need more: after a price rise that is entered
already, or if a weekend once makes the refill come in time and the next time not. An item that starts after the next refill does
not count yet.

This needs the account and its pots, the refill day, a due date for every item and, for split costs, whether the full amount
leaves the account and when the others pay. **If something is missing, there is no target**, only an amount it has to be at
least and a list of what is missing.

If the others pay their part only after the bill, that part has to be there first. This is also true for monthly bills such as
rent: my share comes with the refill, and the part of the others is needed on top until they have paid.

Due dates come from the plan or, if none is entered, from the [transactions](./recurring-payments.md), and so does the day on
which the others pay. Where an item has transactions, they also decide whether a bill is paid: one that came early no longer
counts, and one that is late still does. Without transactions, a due date in the past counts as paid.

## Wealth, emergency fund, goals

- **Net worth** = accounts + depots − loans + things you own at the value you entered. Joint accounts are shown but not counted.
- **The history** has every month end since the first known balance or booking. It leaves out the things you own, because
  nobody knows what they were worth, so it ends below the net worth of today. Months in which an account that held money is
  missing are dashed, and the accounts are named. An account whose first balance is zero was new and leaves no gap, and
  neither does one with less than 1 % of everything.
- **Emergency fund** = accounts and single positions marked for it, e.g. a money market fund inside a depot.
- **Loans** are calculated from the remaining debt, interest rate and monthly payment.
- **Goals** are steps in order, goals for a year, and milestones. One with a metric (portfolio, net worth, emergency fund, debts)
  is ticked off by the figures; the others are ticked off by hand.
- **Forecasts** use one real return for all years. They show what an assumption leads to, not what will happen.
- **Saver's allowance** lists granted and used amounts per bank. It is not a tax calculation.
- **Evaluations** are results worked out elsewhere, for example by your agent, and saved so that chat and app show the same.

## Good to know

- All amounts are euros. Accounts in other currencies need a balance in euros.
- Amounts are stored as 64-bit cents. Shares are calculated without rounding and rounded once, when shown, so a sum can differ
  from its rounded parts by a cent. The portfolio breakdown is the exception: there, all rows add up exactly.
- Plan data is stored unencrypted in the local SQLite database, like transactions.
