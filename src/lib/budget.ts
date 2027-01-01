import type { BudgetLine, BudgetView } from "@/models/typeshare_definitions";

/** Every item of a month, also those that somebody else pays. */
export function budgetLines(budget: BudgetView): BudgetLine[] {
  return [
    ...budget.income,
    ...budget.expenses.flatMap((section) => section.lines),
    ...budget.savings,
    ...budget.paid_by_others,
  ];
}
