//! The tools: one table for the agent (MCP server) and the app (`run_tool` command).

use base64::{
    engine::general_purpose::STANDARD,
    Engine,
};
use diesel::{
    sqlite::SqliteConnection,
    Connection,
};
use schemars::{
    generate::SchemaSettings,
    JsonSchema,
};
use serde::{
    de::DeserializeOwned,
    Serialize,
};
use serde_json::{
    json,
    Map,
    Value,
};

use super::{
    bookings,
    breakdown,
    budget,
    charts,
    goals,
    holdings,
    import,
    import_transactions,
    inputs::*,
    matching,
    model::*,
    overview,
    payday,
    plan::Plan,
    reserve,
    store::{
        self,
        Failure,
        Result,
    },
    taxes,
    types::*,
    views::*,
    wealth,
};

pub struct Tool {
    pub name: &'static str,
    /// Written for the agent: what it answers and when to use it
    pub description: &'static str,
    pub access: Access,
    pub schema: fn() -> Value,
    run: fn(&mut SqliteConnection, Map<String, Value>) -> Result<Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
    /// Writes and may replace or remove what is there
    Destructive,
}

impl Tool {
    pub fn run(&self, connection: &mut SqliteConnection, arguments: Value) -> Result<Value> {
        let arguments = match arguments {
            Value::Object(arguments) => arguments,
            Value::Null => Map::new(),
            _ => return Err("the arguments must be an object".to_string()),
        };
        let run = |connection: &mut SqliteConnection| (self.run)(connection, arguments).map_err(Failure);
        // app and agents share the database: reading sees one state, and writing waits for its turn before it reads
        match self.access {
            Access::Read => connection.transaction(run),
            Access::Write | Access::Destructive => connection.immediate_transaction(run),
        }
        .map_err(|failure| failure.0)
    }
}

pub fn find(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|tool| tool.name == name)
}

/// Run a tool by name.
pub fn run(connection: &mut SqliteConnection, name: &str, arguments: Value) -> Result<Value> {
    find(name).ok_or_else(|| format!("there is no tool '{name}'"))?.run(connection, arguments)
}

// --- helpers -----------------------------------------------------------------------------------------------------------

fn schema_of<T: JsonSchema>() -> Value {
    let settings = SchemaSettings::draft2020_12().with(|settings| {
        settings.inline_subschemas = true;
        settings.meta_schema = None;
    });
    let mut schema = settings.into_generator().into_root_schema_for::<T>().to_value();
    if let Some(schema) = schema.as_object_mut() {
        schema.remove("title");
        schema.remove("description");
        schema.entry("type").or_insert_with(|| json!("object"));
        schema.entry("properties").or_insert_with(|| json!({}));
    }
    schema
}

/// Schema for changing an entry: nothing is required except `required`, because missing fields keep their value.
fn patch_schema<T: JsonSchema>(extra: Value, required: &[&str]) -> Value {
    let mut schema = schema_of::<T>();
    if let Some(properties) = schema["properties"].as_object_mut() {
        for (name, property) in extra.as_object().into_iter().flatten() {
            properties.insert(name.clone(), property.clone());
        }
        for property in properties.values_mut().filter_map(Value::as_object_mut) {
            // a default would read as if leaving the field out reset it
            property.remove("default");
        }
    }
    schema["required"] = json!(required);
    schema
}

fn input<T: DeserializeOwned>(arguments: Map<String, Value>) -> Result<T> {
    store::parse(Value::Object(arguments), "arguments")
}

fn output(result: impl Serialize) -> Result<Value> {
    serde_json::to_value(result).map_err(store::text)
}

/// Answer a question about the plan.
fn read<I: DeserializeOwned, O: Serialize>(
    connection: &mut SqliteConnection,
    arguments: Map<String, Value>,
    answer: impl FnOnce(&Plan, I) -> Result<O>,
) -> Result<Value> {
    let input = input(arguments)?;
    output(answer(&store::load(connection, Day::today())?, input)?)
}

fn take<T: DeserializeOwned>(arguments: &mut Map<String, Value>, name: &str) -> Result<Option<T>> {
    arguments
        .remove(name)
        .filter(|value| !value.is_null())
        .map(|value| store::parse(value, name))
        .transpose()
}

fn with_id(changes: Value) -> Value {
    let mut extra = json!({
        "id": { "type": "integer", "description": "Entry to change; leave out to create one" }
    });
    if let (Some(extra), Value::Object(changes)) = (extra.as_object_mut(), changes) {
        extra.extend(changes);
    }
    extra
}

fn month(plan: &Plan, input: &MonthInput) -> Month {
    input.month.unwrap_or(plan.today.month())
}

// --- the table ---------------------------------------------------------------------------------------------------------

pub static TOOLS: &[Tool] = &[
    Tool {
        name: "overview",
        description: "Start here. Income, expenses, savings and what is left this month; net worth, portfolio, debts, \
                      emergency fund, next goal, tax allowance, upcoming bills, and hints on what needs attention.",
        access: Access::Read,
        schema: schema_of::<MonthInput>,
        run: |connection, arguments| {
            read(connection, arguments, |plan, input| Ok(overview::overview(plan, month(plan, &input))))
        },
    },
    Tool {
        name: "budget",
        description: "The whole monthly budget, item by item: income, expenses by cost type (fixed, security, variable; \
                      essential or extra), savings, what others pay, totals per area of life. Use it for any question \
                      about what something costs per month.",
        access: Access::Read,
        schema: schema_of::<MonthInput>,
        run: |connection, arguments| {
            read(connection, arguments, |plan, input| Ok(budget::budget(plan, month(plan, &input))))
        },
    },
    Tool {
        name: "transfers",
        description: "How much to move from the main account to which pot or account on payday, how full each pot is, and \
                      how much portfolio it would take to pay the pot from withdrawals.",
        access: Access::Read,
        schema: schema_of::<MonthInput>,
        run: |connection, arguments| {
            read(connection, arguments, |plan, input| Ok(budget::transfers(plan, month(plan, &input))))
        },
    },
    Tool {
        name: "yearly_costs",
        description: "Everything that is not paid monthly: yearly and quarterly bills, yearly budgets, what to put aside \
                      per month, and a calendar of when bills are due.",
        access: Access::Read,
        schema: schema_of::<MonthInput>,
        run: |connection, arguments| {
            read(connection, arguments, |plan, input| Ok(budget::yearly_costs(plan, month(plan, &input))))
        },
    },
    Tool {
        name: "reserve_target",
        description: "How much has to be on the account for bills on a day so that every upcoming bill can be paid, item by \
                      item, compared with its balance. If something needed for the answer is missing, there is no target, \
                      only an at_least amount and the list of what is missing: say so, do not guess.",
        access: Access::Read,
        schema: schema_of::<DayInput>,
        run: |connection, arguments| {
            read(connection, arguments, |plan, input: DayInput| {
                Ok(reserve::reserve_target(plan, input.date.unwrap_or(plan.today)))
            })
        },
    },
    Tool {
        name: "transactions",
        description: "Bank transactions: what was paid to or received from somebody, or spent in a time. Filter by account, \
                      days, text, direction, amount or budget item, and add up per month, counterparty or budget item. \
                      The total covers everything that matches, not only what is listed. Transfers between my own accounts \
                      are left out unless asked for. known_days says for which days there are transactions at all.",
        access: Access::Read,
        schema: schema_of::<TransactionsInput>,
        run: |connection, arguments| read(connection, arguments, bookings::transactions),
    },
    Tool {
        name: "recurring_payments",
        description: "Payments that come back every 1, 2, 3, 6 or 12 months, found in the transactions: payee, rhythm, next \
                      expected day, price changes, what is late or has ended, and the budget item each belongs to. Also \
                      lists budget items whose transactions are not known for certain, with candidates and reasons: ask \
                      which one is right, or set its payee with set_budget_item.",
        access: Access::Read,
        schema: schema_of::<RecurringInput>,
        run: |connection, arguments| read(connection, arguments, matching::recurring_payments),
    },
    Tool {
        name: "until_payday",
        description: "How much is left until the next salary: balance, what recurring payments still take and bring before \
                      payday, item by item, what is then available, and per day. Read missing first: it says what makes \
                      the answer uncertain. Food and other irregular spending is not set aside.",
        access: Access::Read,
        schema: schema_of::<UntilPaydayInput>,
        run: |connection, arguments| read(connection, arguments, payday::until_payday),
    },
    Tool {
        name: "wealth",
        description: "Net worth on a day: all accounts with balances, joint accounts (shown, not counted), things that lose \
                      value, limits, emergency fund with its sources and how many months it covers, and the history: every month end since the \
                      first balance or booking, without things. unknown_before names accounts that are missing before a day.",
        access: Access::Read,
        schema: schema_of::<DayInput>,
        run: |connection, arguments| {
            read(connection, arguments, |plan, input: DayInput| {
                Ok(wealth::wealth(plan, input.date.unwrap_or(plan.today)))
            })
        },
    },
    Tool {
        name: "loans",
        description: "Loans: remaining debt, rate, payment, months left, payoff month, interest until the end.",
        access: Access::Read,
        schema: schema_of::<NoInput>,
        run: |connection, arguments| read(connection, arguments, |plan, _: NoInput| Ok(wealth::loans(plan))),
    },
    Tool {
        name: "goals",
        description: "Steps, yearly goals and milestones with progress; my rules; how far the portfolio is from paying for \
                      my life (FIRE number, with and without tax) and what would be enough today at a given age.",
        access: Access::Read,
        schema: schema_of::<NoInput>,
        run: |connection, arguments| read(connection, arguments, |plan, _: NoInput| Ok(goals::goals(plan))),
    },
    Tool {
        name: "forecast",
        description: "What if I save a different amount per month? When portfolio and net worth reach the milestones or a \
                      given amount, compared with the plan. Returns are an assumption, not a promise.",
        access: Access::Read,
        schema: schema_of::<ForecastInput>,
        run: |connection, arguments| read(connection, arguments, goals::forecast),
    },
    Tool {
        name: "breakdown",
        description: "What I really own: every fund broken down into its single companies and added to what is held \
                      directly, to the cent, with the sources of each row. Group by company, fund, country, sector or \
                      asset_class; search finds one company. Parts of funds without imported holdings are marked \
                      unresolved.",
        access: Access::Read,
        schema: schema_of::<BreakdownInput>,
        run: |connection, arguments| read(connection, arguments, breakdown::breakdown),
    },
    Tool {
        name: "positions",
        description: "Funds, shares and other positions as bought, per depot, with value and share of the total.",
        access: Access::Read,
        schema: schema_of::<NoInput>,
        run: |connection, arguments| read(connection, arguments, |plan, _: NoInput| Ok(breakdown::positions(plan))),
    },
    Tool {
        name: "taxes",
        description: "German saver's allowance (Freistellungsauftrag): granted, used and left per bank and year.",
        access: Access::Read,
        schema: schema_of::<YearInput>,
        run: |connection, arguments| {
            read(connection, arguments, |plan, input: YearInput| Ok(taxes::taxes(plan, input.year)))
        },
    },
    Tool {
        name: "evaluations",
        description: "Saved results of earlier questions, e.g. whether a loan paid off.",
        access: Access::Read,
        schema: schema_of::<NoInput>,
        run: |connection, arguments| {
            read(connection, arguments, |plan, _: NoInput| Ok(EvaluationsView { evaluations: plan.evaluations.clone() }))
        },
    },
    Tool {
        name: "settings",
        description: "Assumptions and limits: withdrawal rate, return, targets, refill day, my own rules.",
        access: Access::Read,
        schema: schema_of::<NoInput>,
        run: |connection, arguments| {
            read(connection, arguments, |plan, _: NoInput| Ok(plan.settings.clone()))
        },
    },
    Tool {
        name: "accounts",
        description: "All accounts as entered, also hidden ones, with their ids and latest balance.",
        access: Access::Read,
        schema: schema_of::<NoInput>,
        run: |connection, arguments| {
            let NoInput {} = input(arguments)?;
            let accounts = store::accounts(connection)?;
            let accounts = accounts.iter().map(|account| wealth::account_view(account, Day::today())).collect();
            output(AccountsView { accounts })
        },
    },
    Tool {
        name: "pots",
        description: "The pots as entered, with their ids: group, account and cap.",
        access: Access::Read,
        schema: schema_of::<NoInput>,
        run: |connection, arguments| {
            read(connection, arguments, |plan, _: NoInput| {
                let pots = plan.pots.iter().map(|pot| PotEntry { id: pot.id, pot: pot.data.clone() });
                Ok(PotsView { pots: pots.collect() })
            })
        },
    },
    Tool {
        name: "chart",
        description: "A chart as an image, to show in the chat together with one sentence on what it says.",
        access: Access::Read,
        schema: schema_of::<ChartInput>,
        run: |connection, arguments| {
            read(connection, arguments, |plan, input| {
                let chart = charts::chart(plan, input)?;
                let png_base64 = STANDARD.encode(chart.png);
                Ok(ChartView { title: chart.title, summary: chart.summary, png_base64 })
            })
        },
    },
    Tool {
        name: "set_budget_item",
        description: "Create a budget item, or change one by id. Only the given fields change; null clears one. If an amount \
                      changes from a date on, give change_from, so that past months keep their figures: that makes a new \
                      version of the item. To end an item, set valid_to; versions after that day are removed. Due dates \
                      come from the transactions if they show them; if the item does not find its transactions, set payee.",
        access: Access::Write,
        schema: || {
            patch_schema::<BudgetItem>(
                with_id(json!({
                    "change_from": {
                        "type": "string",
                        "description": "YYYY-MM-DD, the first day of a month: keep the item as it is until the day before \
                                        and apply the changes from this day"
                    }
                })),
                &[],
            )
        },
        run: |connection, mut arguments| {
            let id = take(&mut arguments, "id")?;
            let change_from = take(&mut arguments, "change_from")?;
            output(store::set_budget_item(connection, id, change_from, arguments)?)
        },
    },
    Tool {
        name: "set_pot",
        description: "Create a pot, or change one by id or name: group, account that holds the money, cap.",
        access: Access::Write,
        schema: || patch_schema::<Pot>(with_id(json!({})), &[]),
        run: |connection, mut arguments| {
            let id = take(&mut arguments, "id")?;
            output(store::set_pot(connection, id, arguments)?)
        },
    },
    Tool {
        name: "set_account",
        description: "Create an account, or change one by id or name: kind, bank, whether it belongs to the emergency fund, \
                      is a joint account or should be hidden; its IBAN, so that transfers to it are recognised; for loans the \
                      rate and payment.",
        access: Access::Write,
        schema: || patch_schema::<Account>(with_id(json!({})), &[]),
        run: |connection, mut arguments| {
            let id = take(&mut arguments, "id")?;
            output(store::set_account(connection, id, arguments)?)
        },
    },
    Tool {
        name: "set_balance",
        description: "Record the balance of an account on a day. What is owed on a loan is negative.",
        access: Access::Write,
        schema: schema_of::<SetBalanceInput>,
        run: |connection, arguments| output(store::set_balance(connection, input(arguments)?)?),
    },
    Tool {
        name: "set_position",
        description: "Record what a position in a depot is worth. Creates the security if it is new. Without a quantity, the \
                      known one stays.",
        access: Access::Write,
        schema: schema_of::<SetPositionInput>,
        run: |connection, arguments| output(store::set_position(connection, input(arguments)?)?),
    },
    Tool {
        name: "set_asset",
        description: "Create or change something that loses value: a car, tech, furniture.",
        access: Access::Write,
        schema: || patch_schema::<Asset>(with_id(json!({})), &[]),
        run: |connection, mut arguments| {
            let id = take(&mut arguments, "id")?;
            output(store::set_asset(connection, id, arguments)?)
        },
    },
    Tool {
        name: "set_goal",
        description: "Create or change a step, a yearly goal or a milestone. Set reached_at to tick it off.",
        access: Access::Write,
        schema: || patch_schema::<Goal>(with_id(json!({})), &[]),
        run: |connection, mut arguments| {
            let id = take(&mut arguments, "id")?;
            output(store::set_goal(connection, id, arguments)?)
        },
    },
    Tool {
        name: "set_settings",
        description: "Change assumptions and limits. Only the given ones change; null resets one to its default.",
        access: Access::Write,
        schema: || patch_schema::<Settings>(json!({}), &[]),
        run: |connection, arguments| output(store::set_settings(connection, arguments)?),
    },
    Tool {
        name: "set_tax_allowance",
        description: "Record the saver's allowance at a bank for a year: granted and used.",
        access: Access::Write,
        schema: || patch_schema::<TaxAllowance>(json!({}), &["year", "institution"]),
        run: |connection, arguments| {
            let year = take(&mut arguments.clone(), "year")?.ok_or("year is missing")?;
            let institution: String = take(&mut arguments.clone(), "institution")?.ok_or("institution is missing")?;
            output(store::set_tax_allowance(connection, year, &institution, arguments)?)
        },
    },
    Tool {
        name: "set_evaluation",
        description: "Save a result worked out in the chat, so that the app shows the same figures. Same key: replaced.",
        access: Access::Write,
        schema: schema_of::<Evaluation>,
        run: |connection, arguments| {
            store::set_evaluation(connection, &input(arguments)?)?;
            Ok(json!({ "ok": true }))
        },
    },
    Tool {
        name: "delete_evaluation",
        description: "Remove a saved result by its key.",
        access: Access::Destructive,
        schema: || {
            json!({
                "type": "object",
                "properties": { "key": { "type": "string" } },
                "required": ["key"],
                "additionalProperties": false
            })
        },
        run: |connection, mut arguments| {
            let key: String = take(&mut arguments, "key")?.ok_or("key is missing")?;
            store::delete_evaluation(connection, &key)?;
            Ok(json!({ "ok": true }))
        },
    },
    Tool {
        name: "delete_entry",
        description: "Delete an entry for good, also from past months. To end a budget item, set its valid_to instead. Deleting \
                      a later version of a budget item (see change_from) only undoes that change; deleting the first \
                      version deletes the item. Deleting a pot leaves its items without one.",
        access: Access::Destructive,
        schema: schema_of::<DeleteInput>,
        run: |connection, arguments| {
            store::delete(connection, &input(arguments)?)?;
            Ok(json!({ "ok": true }))
        },
    },
    Tool {
        name: "import_plan",
        description: "Import a plan file (JSON, see export_plan for the format). Every list in the file replaces the stored \
                      one; accounts are updated by name. Use dry_run first.",
        access: Access::Destructive,
        schema: schema_of::<ImportPlanInput>,
        run: |connection, arguments| output(import::import_plan(connection, input(arguments)?)?),
    },
    Tool {
        name: "export_plan",
        description: "The whole plan in the format import_plan reads, as a backup or to edit it in bulk.",
        access: Access::Write,
        schema: schema_of::<ExportPlanInput>,
        run: |connection, arguments| import::export_plan(connection, Day::today(), input(arguments)?),
    },
    Tool {
        name: "import_fund_holdings",
        description: "Import what a fund consists of from the file its issuer publishes, so that breakdown can show single \
                      companies. Replaces earlier holdings of this fund.",
        access: Access::Write,
        schema: schema_of::<ImportHoldingsInput>,
        run: |connection, arguments| output(holdings::import_fund_holdings(connection, input(arguments)?)?),
    },
    Tool {
        name: "import_transactions",
        description: "Add bank transactions to an account: from a bank statement (CSV or MT940), or as rows read somewhere \
                      else. What is there already is not added again, so overlapping statements do no harm. All or nothing. \
                      Pass the warnings on.",
        access: Access::Write,
        schema: schema_of::<ImportTransactionsInput>,
        run: |connection, arguments| {
            output(import_transactions::import_transactions(connection, Day::today(), input(arguments)?)?)
        },
    },
];

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_tool_has_a_unique_name_and_an_object_schema() {
        let names: HashSet<_> = TOOLS.iter().map(|tool| tool.name).collect();
        assert_eq!(names.len(), TOOLS.len());
        for tool in TOOLS {
            let schema = (tool.schema)();
            assert_eq!(schema["type"], "object", "{}", tool.name);
            assert!(schema["properties"].is_object(), "{}", tool.name);
            assert!(!schema.to_string().contains("$ref"), "{} refers to another schema", tool.name);
        }
    }

    #[test]
    fn a_change_requires_nothing_but_the_changed_fields() {
        let schema = (find("set_budget_item").unwrap().schema)();
        assert_eq!(schema["required"], json!([]));
        assert!(schema["properties"]["change_from"].is_object());
        assert!(schema["properties"]["amount"].get("default").is_none());
    }
}
