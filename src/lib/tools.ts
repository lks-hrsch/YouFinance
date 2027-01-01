import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";
import type {
  Account,
  AccountsView,
  Asset,
  BreakdownInput,
  BreakdownView,
  BudgetItem,
  BudgetView,
  ChartInput,
  ChartView,
  Day,
  DayInput,
  DeleteInput,
  Evaluation,
  EvaluationsView,
  ExportPlanInput,
  ForecastInput,
  ForecastView,
  Goal,
  GoalsView,
  HoldingsSummary,
  ImportHoldingsInput,
  ImportPlanInput,
  ImportSummary,
  ImportTransactionsInput,
  LoansView,
  MonthInput,
  NoInput,
  OverviewView,
  PositionsView,
  Pot,
  PotsView,
  RecurringInput,
  RecurringView,
  ReserveView,
  Saved,
  SetBalanceInput,
  SetPositionInput,
  Settings,
  TaxAllowance,
  TaxesView,
  TransactionsInput,
  TransactionsSummary,
  TransactionsView,
  TransfersView,
  UntilPaydayInput,
  UntilPaydayView,
  WealthView,
  YearInput,
  YearlyCostsView,
} from "@/models/typeshare_definitions";

/** Changes to an entry: fields that are left out keep their value, null clears one. */
export type Changes<T> = { [Field in keyof T]?: T[Field] | null };

interface WithId {
  id?: number;
}

/** The tools of `src-tauri/src/planning/tools.rs`: what goes in and what comes out. */
interface Tools {
  accounts: [NoInput, AccountsView];
  breakdown: [Partial<BreakdownInput>, BreakdownView];
  budget: [MonthInput, BudgetView];
  chart: [ChartInput, ChartView];
  delete_entry: [DeleteInput, { ok: boolean }];
  delete_evaluation: [{ key: string }, { ok: boolean }];
  evaluations: [NoInput, EvaluationsView];
  export_plan: [Partial<ExportPlanInput>, PlanFile];
  forecast: [ForecastInput, ForecastView];
  goals: [NoInput, GoalsView];
  import_fund_holdings: [ImportHoldingsInput, HoldingsSummary];
  import_plan: [Partial<ImportPlanInput>, ImportSummary];
  import_transactions: [ImportTransactionsInput, TransactionsSummary];
  loans: [NoInput, LoansView];
  overview: [MonthInput, OverviewView];
  positions: [NoInput, PositionsView];
  pots: [NoInput, PotsView];
  recurring_payments: [Partial<RecurringInput>, RecurringView];
  reserve_target: [DayInput, ReserveView];
  set_account: [Changes<Account> & WithId, Saved];
  set_asset: [Changes<Asset> & WithId, Saved];
  set_balance: [SetBalanceInput, Saved];
  set_budget_item: [
    Changes<BudgetItem> & WithId & { change_from?: Day },
    Saved,
  ];
  set_evaluation: [Evaluation, { ok: boolean }];
  set_goal: [Changes<Goal> & WithId, Saved];
  set_position: [SetPositionInput, Saved];
  set_pot: [Changes<Pot> & WithId, Saved];
  set_settings: [Changes<Settings>, Settings];
  set_tax_allowance: [
    Changes<TaxAllowance> & Pick<TaxAllowance, "institution" | "year">,
    Saved,
  ];
  settings: [NoInput, Settings];
  taxes: [YearInput, TaxesView];
  transactions: [Partial<TransactionsInput>, TransactionsView];
  transfers: [MonthInput, TransfersView];
  until_payday: [UntilPaydayInput, UntilPaydayView];
  wealth: [DayInput, WealthView];
  yearly_costs: [MonthInput, YearlyCostsView];
}

export type ToolName = keyof Tools;
export type ToolInput<Name extends ToolName> = Tools[Name][0];
export type ToolOutput<Name extends ToolName> = Tools[Name][1];

/** What the app reads from an exported plan */
interface PlanFile {
  accounts?: Account[];
}

const WRITES = /^(set|delete|import)_/;
const views = new Set<() => void>();

/** Run a tool. After a change, everything on screen is read again. */
export async function callTool<Name extends ToolName>(
  name: Name,
  input: ToolInput<Name>
): Promise<ToolOutput<Name>> {
  const output = await invoke<ToolOutput<Name>>("run_tool", {
    name,
    arguments: input,
  });
  if (WRITES.test(name)) {
    for (const reload of views) {
      reload();
    }
  }
  return output;
}

export interface ToolState<Output> {
  /** Stays on screen while newer data is loading */
  data?: Output;
  error?: string;
  loading: boolean;
  reload: () => void;
}

/** The answer of a tool, kept up to date after changes made here or, once the window has the focus again, by an agent. */
export function useTool<Name extends ToolName>(
  name: Name,
  input: ToolInput<Name>
): ToolState<ToolOutput<Name>> {
  const [state, setState] = useState<
    Omit<ToolState<ToolOutput<Name>>, "reload">
  >({ loading: true });
  const latest = useRef(0);
  const arguments_ = JSON.stringify(input);

  const reload = useCallback(async () => {
    latest.current += 1;
    const call = latest.current;
    setState((previous) => ({ ...previous, loading: true }));
    try {
      const data = await callTool(name, JSON.parse(arguments_));
      if (call === latest.current) {
        setState({ data, loading: false });
      }
    } catch (error) {
      if (call === latest.current) {
        setState({ error: errorText(error), loading: false });
      }
    }
  }, [name, arguments_]);

  useEffect(() => {
    reload();
    views.add(reload);
    window.addEventListener("focus", reload);
    return () => {
      views.delete(reload);
      window.removeEventListener("focus", reload);
    };
  }, [reload]);

  return { ...state, reload };
}

/**
 * What a dialog starts with, read only once. If a change by an agent reached a dialog that is open, it would look like an
 * edit by the user.
 */
export function useOnce<Output>(
  load: () => Promise<Output>
): Pick<ToolState<Output>, "data" | "error"> {
  const [state, setState] = useState<{ data?: Output; error?: string }>({});
  const first = useRef(load);
  useEffect(() => {
    first.current().then(
      (data) => setState({ data }),
      (error) => setState({ error: errorText(error) })
    );
  }, []);
  return state;
}

/** Whether two names mean the same entry, as the tools see it. */
export function sameName(a: string, b: string): boolean {
  return a.trim().toLowerCase() === b.trim().toLowerCase();
}

/** The tools answer with a sentence; anything else is a fault of the app. */
export function errorText(error: unknown): string {
  if (typeof error === "string") {
    return error;
  }
  return error instanceof Error ? error.message : "Something went wrong.";
}
