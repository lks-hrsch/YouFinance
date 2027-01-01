"use client";

import { Search, X } from "lucide-react";
import { memo, useDeferredValue, useState } from "react";
import Amount from "@/components/shared/amount";
import { CheckField } from "@/components/shared/fields";
import LineChart from "@/components/shared/line-chart";
import Panel from "@/components/shared/panel";
import { Empty, Loaded } from "@/components/shared/states";
import Tile, { Tiles } from "@/components/shared/tile";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { NativeSelect } from "@/components/ui/native-select";
import { addMonths, money, plain } from "@/lib/format";
import { useTool } from "@/lib/tools";
import {
  type AccountBookings,
  Direction,
  type Month,
  type TransactionGroup,
  TransactionGroupBy,
  type TransactionsView,
} from "@/models/typeshare_definitions";
import { type Filter, inputOf, periods } from "./filter";
import TransactionGroups from "./transaction-groups";
import TransactionTable, { MOST } from "./transaction-table";

const STEP = 100;

const DIRECTIONS = [
  { label: "In and out", value: "" },
  { label: "Only out", value: Direction.Out },
  { label: "Only in", value: Direction.In },
];

const VIEWS = [
  { label: "Single transactions", value: "" },
  { label: "By month", value: TransactionGroupBy.Month },
  { label: "By payee", value: TransactionGroupBy.Counterparty },
  { label: "By budget item", value: TransactionGroupBy.BudgetItem },
];

interface TransactionsTabProps {
  /** Accounts with transactions */
  accounts: AccountBookings[];
  filter: Filter;
  onFilter: (filter: Filter) => void;
}

/** Every transaction that matches, added up, over the months, and one by one or in groups. */
export default function TransactionsTab({
  accounts,
  filter,
  onFilter,
}: TransactionsTabProps) {
  const [by, setBy] = useState<TransactionGroupBy>();
  const shown = useDeferredValue(filter);
  const change = (changed: Partial<Filter>) =>
    onFilter({ ...filter, ...changed });

  /** From a group to the transactions in it */
  const open = (label: string) => {
    if (by === TransactionGroupBy.Month) {
      change({ period: label });
    } else if (by === TransactionGroupBy.BudgetItem) {
      change({ budgetItem: label });
    } else {
      change({ search: label });
    }
    setBy(undefined);
    // the filters that changed are at the top
    window.scrollTo({ top: 0 });
  };

  return (
    <div className="grid gap-4">
      <div className="flex flex-wrap items-center gap-2">
        <div className="relative min-w-52 flex-1 basis-60">
          <Search
            aria-hidden
            className="pointer-events-none absolute top-2.5 left-3 size-4 text-muted-foreground"
          />
          <Input
            aria-label="Search"
            className="bg-card pl-9"
            onChange={(event) => change({ search: event.target.value })}
            placeholder="Payee or text"
            type="search"
            value={filter.search}
          />
        </div>
        <Choice
          label="Account"
          onChange={(account) => change({ account: account || undefined })}
          options={[
            { label: "All accounts", value: "" },
            ...accounts.map(({ account }) => ({
              label: account,
              value: account,
            })),
          ]}
          value={filter.account ?? ""}
        />
        <Choice
          label="Direction"
          onChange={(direction) =>
            change({ direction: (direction as Direction) || undefined })
          }
          options={DIRECTIONS}
          value={filter.direction ?? ""}
        />
        <Choice
          label="Period"
          onChange={(period) => change({ period })}
          options={periods(filter.period)}
          value={filter.period}
        />
        <Choice
          label="Show"
          onChange={(value) =>
            setBy((value as TransactionGroupBy) || undefined)
          }
          options={VIEWS}
          value={by ?? ""}
        />
      </div>
      <div className="flex min-h-6 flex-wrap items-center gap-x-4 gap-y-2">
        <CheckField
          label="With transfers between my own accounts"
          onChange={(transfers) => change({ transfers })}
          value={filter.transfers}
        />
        {filter.budgetItem && (
          <Button
            aria-label={`Budget item ${filter.budgetItem}: show all again`}
            onClick={() => change({ budgetItem: undefined })}
            size="xs"
            variant="secondary"
          >
            Budget item: {filter.budgetItem}
            <X aria-hidden />
          </Button>
        )}
      </div>
      <Results by={by} filter={shown} onFilter={onFilter} onOpen={open} />
    </div>
  );
}

function Choice({
  label,
  onChange,
  options,
  value,
}: {
  label: string;
  onChange: (value: string) => void;
  options: { label: string; value: string }[];
  value: string;
}) {
  return (
    <div>
      <NativeSelect
        aria-label={label}
        className="bg-card"
        onChange={(event) => onChange(event.target.value)}
        value={value}
      >
        {options.map((option) => (
          <option key={option.value} value={option.value}>
            {option.label}
          </option>
        ))}
      </NativeSelect>
    </div>
  );
}

interface ResultsProps {
  by?: TransactionGroupBy;
  filter: Filter;
  onFilter: (filter: Filter) => void;
  onOpen: (label: string) => void;
}

/** Only drawn again when there is something else to show, not with every letter that is typed. */
const Results = memo(
  function Results({ by, filter, onFilter, onOpen }: ResultsProps) {
    const input = inputOf(filter);
    const question = JSON.stringify([by, input]);
    // another question starts with the newest ones again
    const [more, setMore] = useState({ limit: STEP, question });
    const limit = more.question === question ? more.limit : STEP;
    // the months are always needed, for the chart
    const months = useTool("transactions", {
      ...input,
      group_by: TransactionGroupBy.Month,
    });
    const byMonth = by === TransactionGroupBy.Month;
    const others = useTool(
      "transactions",
      by && !byMonth ? { ...input, group_by: by } : { ...input, limit }
    );
    const view = byMonth ? months : others;
    return (
      <Loaded className="grid gap-4" state={view}>
        {(data) => (
          <>
            <Totals view={data} />
            {months.data && <PerMonth view={months.data} />}
            <Panel flush>
              {data.total.count === 0 && (
                <Nothing filter={filter} onFilter={onFilter} />
              )}
              {by && data.groups.length > 0 && (
                <TransactionGroups by={by} onOpen={onOpen} view={data} />
              )}
              {data.transactions.length > 0 && (
                <TransactionTable
                  onMore={() =>
                    setMore({ limit: Math.min(limit + STEP, MOST), question })
                  }
                  view={data}
                />
              )}
            </Panel>
          </>
        )}
      </Loaded>
    );
  },
  (before, after) => before.by === after.by && before.filter === after.filter
);

function Totals({ view }: { view: TransactionsView }) {
  const { other_currencies, own_transfers_left_out: left_out, total } = view;
  return (
    <div>
      <Tiles className="grid-cols-2 sm:grid-cols-4">
        <Tile label="Out" value={<Amount value={total.money_out} />} />
        <Tile label="In" value={<Amount value={total.money_in} />} />
        <Tile label="In minus out" value={<Amount value={total.net} />} />
        <Tile label="Transactions" value={plain(total.count)} />
      </Tiles>
      <ul className="mt-1.5 px-1 text-muted-foreground text-xs empty:hidden">
        {left_out && (
          <li>
            Not counted: {plain(left_out.count)} transfers between your own
            accounts
          </li>
        )}
        {other_currencies.map(({ currency, money_in, money_out }) => (
          <li key={currency}>
            Not in these sums: {money(money_out, currency)} out and{" "}
            {money(money_in, currency)} in
          </li>
        ))}
      </ul>
    </div>
  );
}

/** Months in which nothing was booked are missing in the answer of the tool. */
function everyMonth(groups: TransactionGroup[]) {
  const totals = new Map(groups.map(({ label, total }) => [label, total]));
  const months: Month[] = [];
  const last = groups.at(-1)?.label;
  for (
    let month = groups[0]?.label;
    month <= last;
    month = addMonths(month, 1)
  ) {
    months.push(month);
  }
  const values = (sum: "money_in" | "money_out") =>
    months.map((month) => totals.get(month)?.[sum] ?? 0);
  return { months, moneyIn: values("money_in"), moneyOut: values("money_out") };
}

/** One month is no development. */
const LEAST_MONTHS = 2;

function PerMonth({ view }: { view: TransactionsView }) {
  const { months, moneyIn, moneyOut } = everyMonth(view.groups);
  if (months.length < LEAST_MONTHS || view.more_groups > 0) {
    return null;
  }
  const lines = [
    { area: true, color: "var(--chart-1)", label: "Out", values: moneyOut },
    { color: "var(--chart-3)", label: "In", values: moneyIn },
  ].filter((line) => line.values.some((value) => value > 0));
  return (
    lines.length > 0 && (
      <Panel title="Per month">
        <LineChart
          height={170}
          lines={lines}
          months={months}
          title="Money out and in per month"
        />
      </Panel>
    )
  );
}

function Nothing({
  filter,
  onFilter,
}: {
  filter: Filter;
  onFilter: (filter: Filter) => void;
}) {
  const search = filter.search.trim();
  const isNarrowed =
    filter.period !== "all" ||
    !filter.transfers ||
    Boolean(filter.account || filter.budgetItem || filter.direction);
  return (
    <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
      <Empty>
        {search
          ? `No transaction ${isNarrowed ? "in this selection " : ""}matches “${search}”.`
          : "There are no transactions in this selection."}
      </Empty>
      {isNarrowed && (
        <Button
          onClick={() => onFilter({ period: "all", search, transfers: true })}
          size="sm"
          variant="outline"
        >
          {search ? "Search in all transactions" : "Show all transactions"}
        </Button>
      )}
    </div>
  );
}
