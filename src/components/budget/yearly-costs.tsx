"use client";

import { useState } from "react";
import Amount from "@/components/shared/amount";
import DueDate from "@/components/shared/due-date";
import LinkButton from "@/components/shared/link-button";
import Panel from "@/components/shared/panel";
import { Empty } from "@/components/shared/states";
import { euro, monthName, plain, roundEuro } from "@/lib/format";
import { interval } from "@/lib/labels";
import { cn } from "@/lib/utils";
import type {
  CalendarMonth,
  YearlyCost,
  YearlyCostsView,
} from "@/models/typeshare_definitions";

interface YearlyCostsProps {
  costs: YearlyCostsView;
  onEditItem: (id: number) => void;
}

const MONTHS = Array.from({ length: 12 }, (_, index) => index + 1);

/** When in the year the bills come; a month shows what is in it. */
export function BillCalendar({ costs }: { costs: YearlyCostsView }) {
  const [chosen, setChosen] = useState(() => Number(costs.month.slice(5)));
  const largest = Math.max(...costs.calendar.map((month) => month.total), 0);
  // the tool leaves out months without bills
  const months = MONTHS.map(
    (number) =>
      costs.calendar.find((month) => month.month === number) ?? {
        bills: [],
        month: number,
        total: 0,
      }
  );
  return (
    <Panel
      description="My share of the yearly and quarterly bills. Pick a month to see what is due."
      title="Bills by month"
    >
      <div className="grid grid-cols-12 gap-0.5">
        {months.map((month) => (
          <MonthColumn
            chosen={month.month === chosen}
            key={month.month}
            largest={largest}
            month={month}
            onChoose={() => setChosen(month.month)}
          />
        ))}
      </div>
      <div className="mt-3 min-h-16 border-t pt-3 text-[13px]" role="status">
        <MonthBills month={months[chosen - 1]} />
      </div>
      {costs.due_date_unknown.length > 0 && (
        <p className="mt-2 text-muted-foreground text-xs">
          Not in the calendar, because the due date is unknown:{" "}
          {costs.due_date_unknown.join(", ")}
        </p>
      )}
    </Panel>
  );
}

function MonthColumn({
  chosen,
  largest,
  month,
  onChoose,
}: {
  chosen: boolean;
  largest: number;
  month: CalendarMonth;
  onChoose: () => void;
}) {
  return (
    <button
      aria-label={`${monthName(month.month)}: ${euro(month.total)}`}
      aria-pressed={chosen}
      className={cn(
        "flex flex-col items-center rounded-md px-0.5 pt-1 pb-1.5 outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring",
        chosen && "bg-muted"
      )}
      onClick={onChoose}
      type="button"
    >
      <span className="flex h-28 w-full flex-col items-center justify-end border-chart-rest border-b">
        {month.total > 0 && (
          <>
            <span className="whitespace-nowrap pb-0.5 text-[11px] tabular-nums">
              {roundEuro(month.total)}
            </span>
            <span
              className="min-h-0.5 w-full max-w-6 rounded-t-[4px] bg-chart-1"
              style={{ height: `${(month.total / largest) * 78}%` }}
            />
          </>
        )}
      </span>
      <span
        className={cn(
          "pt-1 text-muted-foreground text-xs",
          chosen && "font-semibold text-foreground"
        )}
      >
        {monthName(month.month)}
      </span>
    </button>
  );
}

function MonthBills({ month }: { month: CalendarMonth }) {
  if (month.bills.length === 0) {
    return (
      <p className="text-muted-foreground">
        No bills in {monthName(month.month)}.
      </p>
    );
  }
  return (
    <ul className="grid gap-x-8 gap-y-1 sm:grid-cols-2">
      {month.bills.map((bill) => (
        <li className="flex justify-between gap-4" key={bill.label}>
          <span>{bill.label}</span>
          <Amount className="font-medium" value={bill.amount} />
        </li>
      ))}
    </ul>
  );
}

export default function YearlyCosts({ costs, onEditItem }: YearlyCostsProps) {
  const head = "px-2 py-2 font-medium text-muted-foreground text-xs";
  return (
    <Panel
      description="Everything that is not paid monthly, and what to put aside for it"
      flush
      title="Yearly costs"
    >
      {costs.bills.length + costs.budgets.length === 0 ? (
        <div className="px-4 pb-3">
          <Empty>All costs are monthly so far.</Empty>
        </div>
      ) : (
        <div className="overflow-x-auto">
          <table className="w-full min-w-[46rem] text-[13px]">
            <thead>
              <tr>
                <th className={cn(head, "pl-4 text-left")} scope="col">
                  Name
                </th>
                <th className={cn(head, "text-right")} scope="col">
                  Bill
                </th>
                <th className={cn(head, "text-left")} scope="col">
                  Every
                </th>
                <th className={cn(head, "text-right")} scope="col">
                  People
                </th>
                <th className={cn(head, "text-right")} scope="col">
                  My share / year
                </th>
                <th className={cn(head, "text-right")} scope="col">
                  Aside / month
                </th>
                <th className={cn(head, "text-left")} scope="col">
                  Pot
                </th>
                <th className={cn(head, "pr-4 text-right")} scope="col">
                  Next due
                </th>
              </tr>
            </thead>
            <CostRows
              costs={costs.bills}
              onEditItem={onEditItem}
              reserve={costs.monthly_reserve_bills}
              title="Bills"
            />
            <CostRows
              costs={costs.budgets}
              onEditItem={onEditItem}
              title="Yearly budgets"
            />
            <tbody>
              <tr className="font-semibold">
                <th
                  className="border-t px-2 py-2 pl-4 text-left"
                  colSpan={4}
                  scope="row"
                >
                  Total
                </th>
                <td className="border-t px-2 py-2 text-right">
                  <Amount value={costs.yearly_total} />
                </td>
                <td className="border-t px-2 py-2 text-right">
                  <Amount value={costs.monthly_reserve} />
                </td>
                <td className="border-t" colSpan={2} />
              </tr>
            </tbody>
          </table>
        </div>
      )}
    </Panel>
  );
}

function CostRows({
  costs,
  onEditItem,
  reserve,
  title,
}: {
  costs: YearlyCost[];
  onEditItem: (id: number) => void;
  reserve?: number;
  title: string;
}) {
  if (costs.length === 0) {
    return null;
  }
  const cell = "border-t border-border/60 px-2 py-1.5";
  return (
    <tbody>
      <tr className="bg-muted/70 font-semibold">
        <th
          className="border-t px-2 py-1.5 pl-4 text-left"
          colSpan={5}
          scope="rowgroup"
        >
          {title}
        </th>
        <td className="border-t px-2 py-1.5 text-right">
          {reserve !== undefined && <Amount value={reserve} />}
        </td>
        <td className="border-t" colSpan={2} />
      </tr>
      {costs.map((cost) => (
        <tr key={cost.id}>
          <td className={cn(cell, "pl-4")}>
            <LinkButton onClick={() => onEditItem(cost.id)}>
              {cost.name}
            </LinkButton>
          </td>
          <td className={cn(cell, "text-right text-muted-foreground")}>
            <Amount value={cost.amount} />
          </td>
          <td className={cn(cell, "whitespace-nowrap text-muted-foreground")}>
            {interval(cost.interval_months)}
          </td>
          <td className={cn(cell, "text-right text-muted-foreground")}>
            {cost.split_by > 1 ? plain(cost.split_by) : ""}
          </td>
          <td className={cn(cell, "text-right font-medium")}>
            <Amount value={cost.my_yearly_share} />
          </td>
          <td className={cn(cell, "text-right font-medium")}>
            <Amount value={cost.monthly_reserve} />
          </td>
          <td className={cn(cell, "text-muted-foreground")}>{cost.pot}</td>
          <td
            className={cn(
              cell,
              "whitespace-nowrap pr-4 text-right text-muted-foreground tabular-nums"
            )}
          >
            <DueDate
              day={cost.next_due}
              fromTransactions={cost.due_from_transactions}
            />
          </td>
        </tr>
      ))}
    </tbody>
  );
}
