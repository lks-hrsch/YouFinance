"use client";

import ErrorDialog from "@/components/shared/error-dialog";
import { budgetLines } from "@/lib/budget";
import { longMonth } from "@/lib/format";
import { callTool, useOnce } from "@/lib/tools";
import type {
  BudgetItem,
  BudgetLine,
  BudgetView,
  Day,
  Month,
} from "@/models/typeshare_definitions";
import ItemDialog from "./item-dialog";

export type Editing =
  | {
      /** When it is due by the transactions. Only shown, never stored */
      nextDue?: Day;
      start: Partial<BudgetItem>;
    }
  /** The month that is shown, the item may also start later */
  | { id: number; month?: Month };

const EMPTY: Partial<BudgetItem> = {
  covered_by_emergency_fund: false,
  essential: true,
  interval_months: 1,
  split_by: 1,
};

/** An item that starts later is not in the budget of the month, only among its upcoming changes. */
async function find(budget: BudgetView, id: number): Promise<BudgetLine> {
  const isWanted = (line: BudgetLine) => line.id === id;
  const line = budgetLines(budget).find(isWanted);
  if (line) {
    return line;
  }
  const start = budget.upcoming_changes.find(
    (change) => change.id === id && change.starts
  );
  const later =
    start && (await callTool("budget", { month: start.date.slice(0, 7) }));
  const found = later && budgetLines(later).find(isWanted);
  if (!found) {
    throw new Error(
      `This item is not in the budget from ${longMonth(budget.month)} on. It may have been changed or deleted in the meantime.`
    );
  }
  return found;
}

async function open(editing: Editing) {
  const [budget, { pots }, { payments }] = await Promise.all([
    callTool("budget", "id" in editing ? { month: editing.month } : {}),
    callTool("pots", {}),
    // only to suggest payees, an item can be edited without them
    callTool("recurring_payments", { not_in_plan: true }).catch(() => ({
      payments: [],
    })),
  ]);
  const all = budgetLines(budget);
  const suggestions = {
    areas: [...new Set(all.map((line) => line.item.area))].sort(),
    payees: [...new Set(payments.map((payment) => payment.payee))].sort(),
    pots: pots.map(({ pot }) => pot.name).sort(),
  };
  if ("start" in editing) {
    const last = Math.max(0, ...all.map((line) => line.item.sort_order ?? 0));
    const item = { ...EMPTY, sort_order: last + 10, ...editing.start };
    return { ...suggestions, item, nextDue: editing.nextDue };
  }
  const line = await find(budget, editing.id);
  return {
    ...suggestions,
    booked: line.booked,
    id: line.id,
    item: line.item,
    nextDue: line.next_due,
  };
}

interface ItemEditorProps {
  editing: Editing;
  onClose: () => void;
}

/** Opens the dialog for an item that is only known by its id, or for a new one. */
export default function ItemEditor({ editing, onClose }: ItemEditorProps) {
  const { data, error } = useOnce(() => open(editing));
  if (error) {
    return (
      <ErrorDialog message={error} onClose={onClose} title="Budget item" />
    );
  }
  return data && <ItemDialog {...data} onClose={onClose} />;
}
