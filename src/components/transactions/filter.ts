import { addMonths, lastDayOfMonth, longMonth, today } from "@/lib/format";
import type {
  Day,
  Direction,
  Month,
  TransactionsInput,
} from "@/models/typeshare_definitions";

/** One of the periods below, or a single month */
export type Period = keyof typeof PERIODS | Month;

export interface Filter {
  account?: string;
  /** Name of the item */
  budgetItem?: string;
  direction?: Direction;
  period: Period;
  search: string;
  /** Also transfers between own accounts */
  transfers: boolean;
}

export const NO_FILTER: Filter = {
  period: "12_months",
  search: "",
  transfers: false,
};

const PERIODS = {
  this_month: "This month",
  last_month: "Last month",
  this_year: "This year",
  "12_months": "Last 12 months",
  all: "All",
};

/** The periods to choose from, with the month that was picked elsewhere. */
export function periods(chosen: Period): { label: string; value: Period }[] {
  const usual = Object.entries(PERIODS).map(([value, label]) => ({
    label,
    value: value as Period,
  }));
  return Object.hasOwn(PERIODS, chosen)
    ? usual
    : [...usual, { label: longMonth(chosen), value: chosen }];
}

function daysOf(period: Period): { from?: Day; to?: Day } {
  const month = today().slice(0, 7);
  const whole = (one: Month) => ({
    from: `${one}-01`,
    to: lastDayOfMonth(one),
  });
  switch (period) {
    case "all":
      return {};
    case "this_month":
      return whole(month);
    case "last_month":
      return whole(addMonths(month, -1));
    case "this_year":
      return { from: `${month.slice(0, 4)}-01-01` };
    case "12_months":
      // whole months, this one is the last
      return { from: `${addMonths(month, -11)}-01` };
    default:
      return whole(period);
  }
}

export function inputOf(filter: Filter): Partial<TransactionsInput> {
  return {
    account: filter.account,
    budget_item: filter.budgetItem,
    direction: filter.direction,
    include_transfers: filter.transfers,
    search: filter.search.trim() || undefined,
    ...daysOf(filter.period),
  };
}
