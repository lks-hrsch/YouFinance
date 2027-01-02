import {
  AccountKind,
  CostType,
  Debit,
  ItemKind,
  MatchedBy,
  Metric,
  type RecurringPayment,
  SecurityKind,
} from "@/models/typeshare_definitions";
import { longMonth, ordinal } from "./format";

function options<Value extends string>(labels: Record<Value, string>) {
  return (Object.keys(labels) as Value[]).map((value) => ({
    label: labels[value],
    value,
  }));
}

export const ITEM_KINDS = options<ItemKind>({
  [ItemKind.Income]: "Income",
  [ItemKind.Expense]: "Expense",
  [ItemKind.Saving]: "Saving",
});

/** As the tools name them */
export const COST_TYPE: Record<CostType, string> = {
  [CostType.Fixed]: "Fixed costs",
  [CostType.Security]: "Security",
  [CostType.Variable]: "Variable costs",
};
export const COST_TYPES = options(COST_TYPE);

/** The same colour for the same kind of cost on every page. */
export const COST_COLORS: Record<CostType, string> = {
  [CostType.Fixed]: "bg-chart-1",
  [CostType.Security]: "bg-chart-2",
  [CostType.Variable]: "bg-chart-3",
};
export const SAVING_COLOR = "bg-chart-4";

export const DEBITS = options<Debit>({
  [Debit.Full]: "The full bill",
  [Debit.Share]: "Only my share",
});

export const ACCOUNT_KIND: Record<AccountKind, string> = {
  [AccountKind.Checking]: "Checking",
  [AccountKind.Savings]: "Savings",
  [AccountKind.MoneyMarket]: "Money market",
  [AccountKind.Depot]: "Depots",
  [AccountKind.P2p]: "P2P lending",
  [AccountKind.Crypto]: "Crypto",
  [AccountKind.Cash]: "Cash",
  [AccountKind.Loan]: "Loans",
  [AccountKind.Other]: "Other",
};
export const ACCOUNT_KINDS = options(ACCOUNT_KIND);

export const SECURITY_KIND: Record<SecurityKind, string> = {
  [SecurityKind.Stock]: "Share",
  [SecurityKind.Fund]: "Fund",
  [SecurityKind.Bond]: "Bond",
  [SecurityKind.MoneyMarket]: "Money market",
  [SecurityKind.Commodity]: "Commodity",
  [SecurityKind.Crypto]: "Crypto",
  [SecurityKind.Cash]: "Cash",
  [SecurityKind.Other]: "Other",
};

export const METRICS = options<Metric>({
  [Metric.Portfolio]: "Portfolio",
  [Metric.NetWorth]: "Net worth",
  [Metric.EmergencyFund]: "Emergency fund in euros",
  [Metric.EmergencyFundMonths]: "Emergency fund in months",
  [Metric.Debts]: "Debts, at or below",
});

const INTERVALS: Record<number, string> = {
  1: "monthly",
  2: "2 months",
  3: "3 months",
  6: "6 months",
  12: "yearly",
};

export function interval(months: number): string {
  if (months > 12 && months % 12 === 0) {
    return `${months / 12} years`;
  }
  return INTERVALS[months] ?? `${months} months`;
}

/** every month, every 3 months, every year */
export function every(months: number): string {
  if (months === 1) {
    return "every month";
  }
  return months === 12 ? "every year" : `every ${interval(months)}`;
}

/** When a payment comes back: every month, around the 2nd */
export function rhythm({
  day,
  interval_months,
  last,
}: Pick<RecurringPayment, "day" | "interval_months" | "last">): string {
  if (interval_months >= 12) {
    return `${every(interval_months)}, in ${longMonth(last.slice(0, 7)).split(" ")[0]}`;
  }
  return `${every(interval_months)}, ${day === 31 ? "at the end" : `around the ${ordinal(day)}`}`;
}

/** Why a payment and an item of the budget belong together */
export const MATCHED_BY: Record<MatchedBy, string> = {
  [MatchedBy.Payee]: "it is what the item is recognised by",
  [MatchedBy.Name]: "the name of the item fits",
  [MatchedBy.Word]: "one word of the name, the amount and the rhythm fit",
  [MatchedBy.Amount]: "the amount and the rhythm fit, and nothing else does",
};
