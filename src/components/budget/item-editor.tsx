"use client";

import ErrorDialog from "@/components/shared/error-dialog";
import { longMonth } from "@/lib/format";
import { callTool, useOnce } from "@/lib/tools";
import type {
  BudgetItem,
  BudgetLine,
  BudgetView,
  Month,
} from "@/models/typeshare_definitions";
import ItemDialog from "./item-dialog";

export type Editing =
  | { start: Partial<BudgetItem> }
  /** The month that is shown, the item may also start later */
  | { id: number; month?: Month };

const EMPTY: Partial<BudgetItem> = {
  covered_by_emergency_fund: false,
  essential: true,
  interval_months: 1,
  split_by: 1,
};

function lines(budget: BudgetView): BudgetLine[] {
  return [
    ...budget.income,
    ...budget.expenses.flatMap((section) => section.lines),
    ...budget.savings,
    ...budget.paid_by_others,
  ];
}

/** An item that starts later is not in the budget of the month, only among its upcoming changes. */
async function find(budget: BudgetView, id: number): Promise<BudgetLine> {
  const isWanted = (line: BudgetLine) => line.id === id;
  const line = lines(budget).find(isWanted);
  if (line) {
    return line;
  }
  const start = budget.upcoming_changes.find(
    (change) => change.id === id && change.starts
  );
  const later =
    start && (await callTool("budget", { month: start.date.slice(0, 7) }));
  const found = later && lines(later).find(isWanted);
  if (!found) {
    throw new Error(
      `This item is not in the budget from ${longMonth(budget.month)} on. It may have been changed or deleted in the meantime.`
    );
  }
  return found;
}

async function open(editing: Editing) {
  const [budget, { pots }] = await Promise.all([
    callTool("budget", "id" in editing ? { month: editing.month } : {}),
    callTool("pots", {}),
  ]);
  const all = lines(budget);
  const suggestions = {
    areas: [...new Set(all.map((line) => line.item.area))].sort(),
    pots: pots.map(({ pot }) => pot.name).sort(),
  };
  if ("start" in editing) {
    const last = Math.max(0, ...all.map((line) => line.item.sort_order ?? 0));
    const item = { ...EMPTY, sort_order: last + 10, ...editing.start };
    return { ...suggestions, item };
  }
  const { id, item } = await find(budget, editing.id);
  return { ...suggestions, id, item };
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
