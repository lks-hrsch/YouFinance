//! The plan file: the whole plan as JSON, to move it in and out by hand until there is an integration for everything.

use diesel::{
    prelude::*,
    sqlite::SqliteConnection,
};
use schemars::JsonSchema;
use serde::{
    Deserialize,
    Serialize,
};
use serde_with::skip_serializing_none;

use super::{
    inputs::*,
    model::*,
    plan::*,
    store::*,
    types::*,
};
use crate::schema::*;

const FORMAT: &str = "youfinance-plan";
const VERSION: i32 = 1;

/// A list that is present replaces what is stored. Accounts are the exception: they are matched by name and updated,
/// because transactions hang on them. Lists that are left out stay untouched.
#[skip_serializing_none]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct PlanFile {
    /// "youfinance-plan"
    pub format: String,
    /// 1
    pub version: i32,
    pub settings: Option<Settings>,
    pub accounts: Option<Vec<Account>>,
    pub pots: Option<Vec<Pot>>,
    pub budget_items: Option<Vec<BudgetItem>>,
    pub securities: Option<Vec<PlanSecurity>>,
    pub positions: Option<Vec<PlanPosition>>,
    pub assets: Option<Vec<Asset>>,
    pub goals: Option<Vec<Goal>>,
    pub tax_allowances: Option<Vec<TaxAllowance>>,
    pub evaluations: Option<Vec<Evaluation>>,
}

#[skip_serializing_none]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanSecurity {
    pub isin: Option<String>,
    pub name: String,
    #[serde(default)]
    pub kind: SecurityKind,
    pub country: Option<String>,
    pub sector: Option<String>,
    pub holdings_as_of: Option<Day>,
    pub holdings_source: Option<String>,
    /// What the fund consists of; left out: known holdings stay
    pub holdings: Option<Vec<Holding>>,
}

#[skip_serializing_none]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanPosition {
    /// Name of the account
    pub account: String,
    /// ISIN of the security, or its name if it has none
    pub security: String,
    pub quantity: Option<f64>,
    pub value: Money,
    pub as_of: Day,
    #[serde(default)]
    pub emergency_fund: bool,
}

pub fn import_plan(connection: &mut SqliteConnection, input: ImportPlanInput) -> Result<ImportSummary> {
    let plan = match (input.plan, input.path) {
        (Some(plan), None) => plan,
        (None, Some(path)) => {
            let content = std::fs::read_to_string(&path).map_err(|error| format!("{path}: {error}"))?;
            serde_json::from_str(&content).map_err(|error| format!("{path}: {error}"))?
        }
        _ => return Err("give either path or plan".to_string()),
    };
    let file: PlanFile = parse(plan, "plan")?;
    if file.format != FORMAT || file.version != VERSION {
        return Err(format!("this is not a plan file: format must be '{FORMAT}' and version {VERSION}"));
    }

    // a dry run does everything and then rolls back, so it finds every problem a real run would
    let mut imported = Vec::new();
    let outcome = connection.transaction::<_, Failure, _>(|connection| {
        imported = write(connection, file)?;
        if input.dry_run {
            return Err(Failure(String::new()));
        }
        Ok(())
    });
    match outcome {
        Err(failure) if !(input.dry_run && failure.0.is_empty()) => Err(failure.0),
        _ => Ok(ImportSummary { dry_run: input.dry_run, imported }),
    }
}

fn write(connection: &mut SqliteConnection, file: PlanFile) -> Result<Vec<ImportCount>> {
    let mut imported = Vec::new();
    let mut count = |what: &str, count: usize| {
        imported.push(ImportCount { what: what.to_string(), count: count as i32 });
    };
    macro_rules! replace_all {
        ($table:ident, $rows:expr) => {
            diesel::delete($table::table).execute(connection).map_err(text)?;
            for row in $rows {
                diesel::insert_into($table::table).values(row).execute(connection).map_err(text)?;
            }
        };
    }

    if let Some(settings) = file.settings {
        settings.check()?;
        diesel::delete(planning_settings::table).execute(connection).map_err(text)?;
        if let serde_json::Value::Object(values) = serde_json::to_value(&settings).map_err(text)? {
            count("settings", values.len());
            set_settings(connection, values)?;
        }
    }
    if let Some(accounts) = file.accounts {
        count("accounts", accounts.len());
        count("balances", accounts.iter().map(|account| account.balances.len()).sum());
        for account in &accounts {
            check_loan(account, account.balances.iter())?;
            let known = account_id(connection, &account.name)?;
            let id = save_account(connection, known, account)?;
            for balance in &account.balances {
                save_balance(connection, id, balance)?;
            }
        }
    }
    if let Some(all) = file.pots {
        count("pots", all.len());
        diesel::delete(pots::table).execute(connection).map_err(text)?;
        for pot in &all {
            save_pot(connection, None, pot).map_err(|error| format!("pot {}: {error}", pot.name))?;
        }
    }
    if let Some(mut items) = file.budget_items {
        count("budget_items", items.len());
        for item in &mut items {
            item.check()?;
            item.pot = item.pot.take().map(|pot| known_pot(connection, &pot)).transpose()?;
        }
        replace_all!(budget_items, &items);
    }
    if let Some(all) = file.securities {
        count("securities", all.len());
        for security in all {
            let name = security.name.clone();
            import_security(connection, security).map_err(|error| format!("security {name}: {error}"))?;
        }
    }
    if let Some(all) = file.positions {
        count("positions", all.len());
        diesel::delete(positions::table).execute(connection).map_err(text)?;
        for position in all {
            import_position(connection, position)?;
        }
    }
    if let Some(all) = file.assets {
        count("assets", all.len());
        all.iter().try_for_each(check_asset)?;
        replace_all!(assets, &all);
    }
    if let Some(all) = file.goals {
        count("goals", all.len());
        all.iter().try_for_each(check_goal)?;
        replace_all!(goals, &all);
    }
    if let Some(all) = file.tax_allowances {
        count("tax_allowances", all.len());
        replace_all!(tax_allowances, &all);
    }
    if let Some(all) = file.evaluations {
        count("evaluations", all.len());
        diesel::delete(evaluations::table).execute(connection).map_err(text)?;
        for evaluation in &all {
            set_evaluation(connection, evaluation)?;
        }
    }
    Ok(imported)
}

fn import_security(connection: &mut SqliteConnection, new: PlanSecurity) -> Result<()> {
    let isin = new.isin.as_deref().map(check_isin).transpose()?;
    let id = save_security(
        connection,
        &Security {
            isin,
            name: new.name,
            kind: new.kind,
            country: new.country,
            sector: new.sector,
            holdings_as_of: new.holdings_as_of,
            holdings_source: new.holdings_source,
        },
    )?;
    match new.holdings {
        Some(holdings) => save_holdings(connection, id, &holdings),
        None => Ok(()),
    }
}

fn import_position(connection: &mut SqliteConnection, new: PlanPosition) -> Result<()> {
    let account_id = known_account(connection, &new.account)?;
    let problem = |problem: &str| format!("position in {}: '{}' {problem}", new.account, new.security);
    let securities = securities::table
        .select((securities::id, securities::isin, securities::name))
        .load::<(i32, Option<String>, String)>(connection)
        .map_err(text)?;
    let by_isin = securities.iter().find(|(_, isin, _)| isin.as_deref() == Some(new.security.trim()));
    let mut named: Vec<_> = securities.iter().filter(|(_, _, name)| same_name(name, &new.security)).collect();
    if named.len() > 1 {
        // a security with an ISIN is meant by its ISIN
        named.retain(|(_, isin, _)| isin.is_none());
    }
    let security_id = match (by_isin, named.as_slice()) {
        (Some((id, ..)), _) | (None, [(id, ..)]) => *id,
        (None, []) => return Err(problem("is not in securities")),
        _ => return Err(problem("is the name of several securities, use the ISIN")),
    };
    if positions(connection)?.iter().any(|known| known.account_id == account_id && known.security_id == security_id) {
        return Err(problem("is listed twice, add the two up"));
    }
    save_position(
        connection,
        &Position {
            account_id,
            security_id,
            quantity: new.quantity,
            value: new.value,
            as_of: new.as_of,
            emergency_fund: new.emergency_fund,
        },
    )?;
    Ok(())
}

pub fn export_plan(connection: &mut SqliteConnection, today: Day, input: ExportPlanInput) -> Result<serde_json::Value> {
    let plan = load(connection, today)?;
    let accounts = accounts(connection)?;
    let name_of = |id: i32| {
        let account = accounts.iter().find(|account| account.id == id);
        account.map(|account| account.name.clone()).unwrap_or_default()
    };
    let file = PlanFile {
        format: FORMAT.to_string(),
        version: VERSION,
        positions: Some(
            // those of hidden accounts too, the plan leaves them out
            positions(connection)?
                .iter()
                .filter_map(|position| {
                    let security = plan.security(position.security_id)?;
                    Some(PlanPosition {
                        account: name_of(position.account_id),
                        security: security.isin.clone().unwrap_or_else(|| security.name.clone()),
                        quantity: position.quantity,
                        value: position.value,
                        as_of: position.as_of,
                        emergency_fund: position.emergency_fund,
                    })
                })
                .collect(),
        ),
        securities: Some(
            plan.securities
                .iter()
                .map(|security| PlanSecurity {
                    isin: security.isin.clone(),
                    name: security.name.clone(),
                    kind: security.kind,
                    country: security.country.clone(),
                    sector: security.sector.clone(),
                    holdings_as_of: security.holdings_as_of,
                    holdings_source: security.holdings_source.clone(),
                    holdings: input.with_holdings.then(|| {
                        let of_fund = plan.holdings.iter().filter(|holding| holding.security_id == security.id);
                        of_fund.map(|holding| holding.holding.clone()).collect()
                    }),
                })
                .collect(),
        ),
        settings: Some(plan.settings),
        // balances that come from transactions or positions are derived, not entered
        accounts: Some(accounts.iter().map(|account| entered(&account.data, input.with_ibans)).collect()),
        pots: Some(entries(plan.pots)),
        budget_items: Some(entries(plan.items)),
        assets: Some(entries(plan.assets)),
        goals: Some(entries(plan.goals)),
        tax_allowances: Some(entries(plan.tax_allowances)),
        evaluations: Some(plan.evaluations),
    };

    let Some(path) = input.path else {
        return serde_json::to_value(file).map_err(text);
    };
    let content = serde_json::to_string_pretty(&file).map_err(text)?;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .and_then(|mut target| std::io::Write::write_all(&mut target, content.as_bytes()))
        .map_err(|error| format!("{path}: {error}"))?;
    Ok(serde_json::json!({ "written_to": path }))
}

fn entries<T>(rows: Vec<Row<T>>) -> Vec<T> {
    rows.into_iter().map(|row| row.data).collect()
}

fn entered(account: &Account, with_iban: bool) -> Account {
    let mut account = account.clone();
    account.iban = account.iban.filter(|_| with_iban);
    account.balances.retain(|balance| !matches!(balance.source.as_str(), "transactions" | "positions"));
    account
}
