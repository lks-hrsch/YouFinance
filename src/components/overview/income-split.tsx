import SplitBar, { type Part } from "@/components/shared/split-bar";
import { Empty } from "@/components/shared/states";
import { COST_COLORS, COST_TYPE, SAVING_COLOR } from "@/lib/labels";
import { type BudgetView, CostType } from "@/models/typeshare_definitions";

/** Where the income goes: costs by type, savings and the rest. */
export default function IncomeSplit({ budget }: { budget: BudgetView }) {
  const { totals } = budget;
  if (totals.income === 0 && totals.expenses === 0) {
    return <Empty>Enter income and expenses on the Budget page.</Empty>;
  }
  const amountOf = (title: string) =>
    budget.by_cost_type.find(({ label }) => label === title)?.amount ?? 0;
  const parts: Part[] = Object.values(CostType).map((type) => ({
    amount: amountOf(COST_TYPE[type]),
    color: COST_COLORS[type],
    label: COST_TYPE[type],
  }));
  parts.push({
    amount: totals.saving,
    color: SAVING_COLOR,
    dark: true,
    label: "Saving",
  });
  if (totals.left > 0) {
    parts.push({
      amount: totals.left,
      color: "bg-chart-rest",
      dark: true,
      label: "Left",
    });
  }
  return <SplitBar label="Where the income goes" parts={parts} />;
}
