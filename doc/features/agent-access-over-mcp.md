# agent access over mcp

Ask your agent about your money in a normal chat and get the answer, or a chart, from the same figures the app shows.

`youfinance-mcp` is a small program that an agent starts on your computer. It speaks the
[Model Context Protocol](https://modelcontextprotocol.io) (MCP) over stdin and stdout, reads and writes the database of the app,
and opens no network connection.

## Set it up

Build the program:

```bash
cargo build --release --manifest-path src-tauri/Cargo.toml --bin youfinance-mcp
```

It is then at `src-tauri/target/release/youfinance-mcp`. Register it with its full path, for example in Claude Code:

```bash
claude mcp add youfinance -- /path/to/youfinance-mcp
```

Most other clients take a JSON configuration:

```json
{
  "mcpServers": {
    "youfinance": {
      "command": "/path/to/youfinance-mcp",
      "args": []
    }
  }
}
```

| Argument | What it does |
| --- | --- |
| `--db <path>` | Use this database, and create it if it does not exist. The environment variable `YOUFINANCE_DB` does the same. |
| `--read-only` | Offer only the tools that change nothing. |
| `--help` | Show the arguments. |

Without `--db` the program uses the database of the app. Start the app once before, because the program does not create that
database. App and agent can be used at the same time.

To try it without your own data, use a new database and ask the agent to import the made-up plan
[`doc/examples/demo-plan.json`](../examples/demo-plan.json):

```bash
claude mcp add youfinance-demo -- /path/to/youfinance-mcp --db /tmp/youfinance-demo.sqlite
```

## What you can ask

- How much do I spend on housing?
- What is left this month, and where does the rest go?
- Show me a chart of my expenses.
- What happens if I save 200 € more every month?
- How many cents of Apple do I own, and through which funds?
- Can I pay all bills from the account for bills until summer?
- How long would my emergency fund last?
- Streaming costs 12.99 € from March on. Please change that.
- What did I pay to the insurer last year, and what did I spend in November?
- Which contracts do I have that are not in my budget?
- How much can I spend until my next salary?

## Tools

These only read:

| Tool | What it answers |
| --- | --- |
| `overview` | Where do I stand? This month, net worth, next goal, upcoming bills and hints. |
| `budget` | What comes in, what does everything cost per month, and what is left? |
| `transfers` | How much goes from the main account to which pot on payday? |
| `yearly_costs` | What is not paid monthly, when is it due, and what do I put aside for it? |
| `reserve_target` | How much has to be on the account for bills today? |
| `transactions` | What did I pay to somebody, or spend in a month? Filters, groups and adds up. |
| `recurring_payments` | What comes back regularly, when next, what changed, and which item of the budget is it? See [Recurring payments](./recurring-payments.md). |
| `until_payday` | How much is left until the next salary, and per day? |
| `wealth` | What do I own and owe, and how did that change? How long does the emergency fund last? |
| `loans` | What is left to pay, until when, and with how much interest? |
| `goals` | Which goals are reached, what is next, and how far is financial independence? |
| `forecast` | What if I save a different amount? |
| `breakdown` | What do I really own, with every fund broken down into its companies, countries or sectors? |
| `positions` | Which funds and shares are in which depot? |
| `taxes` | How much of the saver's allowance is granted, used and left? |
| `evaluations` | What did we work out earlier? |
| `settings` | Which assumptions and limits apply? |
| `accounts` | Which accounts are there, with ids and latest balances? |
| `pots` | Which pots are there, with ids? |
| `chart` | A chart as an image, see below. |

These change something and are missing with `--read-only`:

| Tool | What it does |
| --- | --- |
| `set_budget_item` | Create or change income, an expense or savings, also from a month on. |
| `set_pot` | Create or change a pot. |
| `set_account` | Create or change an account or a loan. |
| `set_balance` | Record the balance of an account on a day. |
| `set_position` | Record what a position in a depot is worth. |
| `set_asset` | Create or change something that loses value, such as a car. |
| `set_goal` | Create, change or tick off a goal. |
| `set_settings` | Change assumptions and limits. |
| `set_tax_allowance` | Record the saver's allowance at a bank. |
| `set_evaluation` | Save a result from the chat, so that the app shows it too. |
| `delete_evaluation` | Remove such a result. |
| `delete_entry` | Delete an entry for good, also from past months. Deleting a price change only undoes that change. |
| `import_plan` | Replace the plan with the one in a file. |
| `export_plan` | Return the whole plan or write it to a new file, as a backup or to edit it. |
| `import_fund_holdings` | Import what a fund consists of from the file of its issuer. |
| `import_transactions` | Add transactions from a bank statement or as rows. What is there already is not added again. |

Each tool tells the client whether it only reads or can destroy something, so that the client can ask you first. Arguments and
results are described in the schemas the program sends.

## Charts

`chart` returns a PNG and a sentence that says what it shows. It uses the same calculations as the other tools and needs
neither the app nor installed fonts.

| `kind` | What it shows |
| --- | --- |
| `expenses` | Expenses by area of life |
| `budget` | How income is spent, saved and left over |
| `net_worth` | Net worth without things and portfolio, at every month end since the first balance or booking |
| `forecast` | The portfolio until the next milestones; with `monthly_saving`, compared with the plan |
| `breakdown` | The largest parts of the portfolio; `by` company, fund, country, sector or asset_class |
| `emergency_fund` | How many months it covers, and the target |
| `goals` | Progress of the milestones |
| `yearly_costs` | Bills that are not paid monthly, by month |
| `spending` | What was really paid in each of the last twelve months, from the transactions |

![Portfolio by company, as the tool returns it](../images/chart-breakdown.webp)

If there is nothing to draw yet, the tool says what is missing instead of returning an empty picture. The font
([Geist](https://github.com/vercel/geist-font), OFL) covers Latin and Cyrillic letters; others appear as empty boxes.

## Privacy

- The database stays on your computer. The program itself sends nothing anywhere.
- **What a tool returns becomes part of your chat.** It goes to the provider of the model your agent uses, unless the model
  runs on your own computer. If you ask about your net worth, the provider sees your accounts and balances.
- IBANs are left out of `transactions` and `export_plan` unless the agent asks for them with `show_ibans` or `with_ibans`.
- Credentials for bank connections are never returned by any tool, and neither are they logged.
- `import_plan`, `import_fund_holdings` and `import_transactions` read the file whose path the agent gives.
- With `--read-only` the agent cannot change anything, which is a good way to start.

## Protocol

The program answers clients of the current protocol revision (2026-07-28, without a handshake) as well as older ones that start
with `initialize` (2024-11-05 to 2025-11-25). Messages are single lines of JSON. Errors within a tool come back as a result with
`isError`, so that the agent can read and correct them.

To try it by hand, use the official inspector:

```bash
npx @modelcontextprotocol/inspector --cli /path/to/youfinance-mcp --db /tmp/youfinance-demo.sqlite --method tools/list
```
