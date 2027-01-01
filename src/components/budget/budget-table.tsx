"use client";

import { Plus, ShieldCheck, TriangleAlert } from "lucide-react";
import type { ReactNode } from "react";
import Amount from "@/components/shared/amount";
import DueDate from "@/components/shared/due-date";
import Status from "@/components/shared/status";
import { Button } from "@/components/ui/button";
import { percent, plain, today } from "@/lib/format";
import { COST_COLORS, interval, SAVING_COLOR } from "@/lib/labels";
import { cn } from "@/lib/utils";
import {
  type BudgetItem,
  type BudgetLine,
  type BudgetView,
  ItemKind,
  type Money,
} from "@/models/typeshare_definitions";
import BookedRemark from "./booked-amount";

interface BudgetTableProps {
  budget: BudgetView;
  onAdd: (start: Partial<BudgetItem>) => void;
  onEdit: (line: BudgetLine) => void;
}

/** Columns that give way first when the table gets narrow. */
const WIDE = "hidden @2xl:table-cell";
const MIDDLE = "hidden @lg:table-cell";

/** The budget as one continuous sheet: sections with their sums, then what is left. */
export default function BudgetTable({
  budget,
  onAdd,
  onEdit,
}: BudgetTableProps) {
  const { totals } = budget;
  const year = Number(budget.month.slice(0, 4));
  const section = {
    // the transactions are compared with the plan of today
    isNow: budget.month === today().slice(0, 7),
    onEdit,
    year,
  };

  return (
    <div className="@container">
      <table className="w-full border-separate border-spacing-0 text-[13px]">
        <ColumnNames />
        <Section
          {...section}
          color="bg-foreground"
          lines={budget.income}
          onAdd={() => onAdd({ kind: ItemKind.Income })}
          title="Income"
          total={totals.income}
        />
        {budget.expenses.length === 0 && (
          <Section
            {...section}
            color="bg-chart-1"
            lines={[]}
            onAdd={() => onAdd({ kind: ItemKind.Expense })}
            title="Expenses"
            total={0}
          />
        )}
        {budget.expenses.map((expenses) => (
          <Section
            {...section}
            color={COST_COLORS[expenses.cost_type]}
            key={expenses.title}
            lines={expenses.lines}
            onAdd={() =>
              onAdd({
                cost_type: expenses.cost_type,
                essential: expenses.essential,
                kind: ItemKind.Expense,
              })
            }
            title={expenses.title}
            total={expenses.total}
          />
        ))}
        <Section
          {...section}
          color={SAVING_COLOR}
          lines={budget.savings}
          onAdd={() => onAdd({ kind: ItemKind.Saving })}
          remark={<SavingRate totals={totals} />}
          title="Saving"
          total={totals.saving}
        />
        <tbody>
          <SumRow
            label="Expenses total"
            remark={
              <>
                <Amount value={totals.optional_expenses} /> of it are extras,{" "}
                <Amount value={totals.yearly_reserve} /> are put aside for later
                bills
              </>
            }
          >
            <Amount value={totals.expenses} />
          </SumRow>
          <SumRow
            className={cn(
              "text-[15px]",
              totals.left < 0 && "bg-critical/5 text-critical-text"
            )}
            label={
              <span className="inline-flex items-center gap-1.5">
                {totals.left < 0 && (
                  <TriangleAlert aria-hidden className="size-4" />
                )}
                Left
              </span>
            }
            remark={
              totals.left < 0
                ? "More is planned than comes in"
                : "Income that is not planned yet"
            }
          >
            <Amount value={totals.left} />
          </SumRow>
        </tbody>
        {budget.paid_by_others.length > 0 && (
          <Section
            {...section}
            color="bg-chart-rest"
            lines={budget.paid_by_others}
            remark="Not part of my budget"
            title="Paid by others"
          />
        )}
      </table>
    </div>
  );
}

function ColumnNames() {
  const cell =
    "sticky top-14 z-10 border-b bg-card px-2 py-2 font-medium text-muted-foreground text-xs";
  return (
    <thead>
      <tr>
        <th className={cn(cell, "rounded-tl-lg pl-4 text-left")} scope="col">
          Name
        </th>
        <th className={cn(cell, "text-right")} scope="col">
          My share / month
        </th>
        <th className={cn(cell, WIDE, "text-right")} scope="col">
          People
        </th>
        <th className={cn(cell, MIDDLE, "text-left")} scope="col">
          Every
        </th>
        <th className={cn(cell, WIDE, "text-right")} scope="col">
          Bill
        </th>
        <th className={cn(cell, MIDDLE, "text-left")} scope="col">
          Pot
        </th>
        <th
          className={cn(cell, WIDE, "text-center")}
          scope="col"
          title="The emergency fund has to cover it"
        >
          <ShieldCheck aria-hidden className="mx-auto size-3.5" />
          <span className="sr-only">Covered by the emergency fund</span>
        </th>
        <th
          className={cn(cell, "rounded-tr-lg pr-4 text-right")}
          scope="col"
          title="With the sign of a bank: not entered, but taken from the transactions"
        >
          Next due
        </th>
      </tr>
    </thead>
  );
}

interface SectionProps {
  color: string;
  isNow: boolean;
  lines: BudgetLine[];
  onAdd?: () => void;
  onEdit: (line: BudgetLine) => void;
  remark?: ReactNode;
  title: string;
  total?: Money;
  year: number;
}

function Section({
  color,
  isNow,
  lines,
  onAdd,
  onEdit,
  remark,
  title,
  total,
  year,
}: SectionProps) {
  const cell = "border-y bg-muted/70 px-2 py-1";
  return (
    <tbody>
      <tr>
        <th
          className={cn(cell, "pl-4 text-left font-semibold")}
          scope="rowgroup"
        >
          <span className="flex items-center gap-2">
            <span
              aria-hidden
              className={cn("size-2.5 shrink-0 rounded-[3px]", color)}
            />
            {title}
          </span>
        </th>
        <td className={cn(cell, "text-right font-semibold")}>
          {total !== undefined && <Amount value={total} />}
        </td>
        <td className={cn(cell, "pr-2")} colSpan={6}>
          <span className="flex min-h-6 items-center justify-end gap-3">
            {remark && (
              <span className="mr-auto pl-3 text-muted-foreground text-xs">
                {remark}
              </span>
            )}
            {onAdd && (
              <Button
                aria-label={`Add to ${title}`}
                className="text-muted-foreground hover:bg-background"
                onClick={onAdd}
                size="xs"
                variant="ghost"
              >
                <Plus aria-hidden />
                Add
              </Button>
            )}
          </span>
        </td>
      </tr>
      {lines.map((line) => (
        <ItemRow
          isNow={isNow}
          key={line.id}
          line={line}
          onEdit={onEdit}
          year={year}
        />
      ))}
    </tbody>
  );
}

/** The transactions do not fit the plan: another amount, or nothing at all. */
function differs({ booked }: BudgetLine): boolean {
  return (
    booked !== undefined &&
    (booked.ended ||
      booked.missing_since !== undefined ||
      booked.planned_amount !== undefined)
  );
}

function ItemRow({
  isNow,
  line,
  onEdit,
  year,
}: {
  isNow: boolean;
  line: BudgetLine;
  onEdit: (line: BudgetLine) => void;
  year: number;
}) {
  const { booked, item } = line;
  const hasRemark = isNow && differs(line);
  const cell = cn("px-2 py-[5px]", !hasRemark && "border-border/60 border-b");
  const remark = item.paid_by ? `paid by ${item.paid_by}` : item.note;
  return (
    <>
      {/* the name is the button, the row only makes it larger */}
      <tr
        className="cursor-pointer last:*:border-b-0 hover:bg-accent/70"
        onClick={() => onEdit(line)}
      >
        <td className={cn(cell, "pl-4")}>
          <button
            className="rounded-sm text-left outline-none focus-visible:ring-2 focus-visible:ring-ring"
            type="button"
          >
            {item.name}
          </button>
          {remark && (
            <span
              className="line-clamp-2 text-muted-foreground text-xs"
              title={remark}
            >
              {remark}
            </span>
          )}
        </td>
        <td className={cn(cell, "text-right font-semibold")}>
          <Amount value={line.monthly_share} />
        </td>
        <td
          className={cn(cell, WIDE, "text-right text-muted-foreground")}
          title={item.shared_with && `Shared with: ${item.shared_with}`}
        >
          {item.split_by > 1 ? plain(item.split_by) : ""}
        </td>
        <td
          className={cn(
            cell,
            MIDDLE,
            "whitespace-nowrap",
            item.interval_months === 1 && "text-muted-foreground"
          )}
        >
          {interval(item.interval_months)}
        </td>
        <td className={cn(cell, WIDE, "text-right text-muted-foreground")}>
          <Amount value={item.amount} />
        </td>
        <td className={cn(cell, MIDDLE, "text-muted-foreground")}>
          {item.pot}
        </td>
        <td className={cn(cell, WIDE, "text-center")}>
          {item.covered_by_emergency_fund && (
            <>
              <ShieldCheck
                aria-hidden
                className="mx-auto size-3.5 text-muted-foreground"
              />
              <span className="sr-only">yes</span>
            </>
          )}
        </td>
        <td
          className={cn(
            cell,
            "whitespace-nowrap pr-4 text-right text-muted-foreground tabular-nums"
          )}
        >
          {line.next_due && (
            <DueDate
              booked={booked}
              day={line.next_due}
              fromTransactions={!item.due_date}
              withoutYear={year}
            />
          )}
        </td>
      </tr>
      {hasRemark && (
        <tr className="last:*:border-b-0">
          <td
            className="border-border/60 border-b px-4 pt-0.5 pb-2 text-xs"
            colSpan={8}
          >
            <BookedRemark line={line} />
          </td>
        </tr>
      )}
    </>
  );
}

function SumRow({
  children,
  className,
  label,
  remark,
}: {
  children: ReactNode;
  className?: string;
  label: ReactNode;
  remark: ReactNode;
}) {
  const cell = "border-t px-2 py-2";
  return (
    <tr className={className}>
      <th className={cn(cell, "pl-4 text-left font-semibold")} scope="row">
        {label}
      </th>
      <td className={cn(cell, "text-right font-bold")}>{children}</td>
      <td
        className={cn(
          cell,
          "pr-4 pl-5 font-normal text-muted-foreground text-xs"
        )}
        colSpan={6}
      >
        {remark}
      </td>
    </tr>
  );
}

function SavingRate({ totals }: { totals: BudgetView["totals"] }) {
  if (totals.saving_rate === undefined) {
    return null;
  }
  const share = `${percent(totals.saving_rate)} of income`;
  if (totals.saving_rate_target === undefined) {
    return share;
  }
  return (
    <Status
      state={
        totals.saving_rate >= totals.saving_rate_target ? "good" : "warning"
      }
    >
      {share}, target {percent(totals.saving_rate_target)}
    </Status>
  );
}
